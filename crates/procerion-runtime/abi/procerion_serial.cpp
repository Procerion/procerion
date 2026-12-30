// SPDX-License-Identifier: MIT OR Apache-2.0
// Serial ports, TCP connections and UDP for the program (the `serial` library, runtime v0.82.0;
// udp:// since v0.98.0).
//
// The library's FB_SERIAL_PORT calls these from its {external} blocks: a serial port of the PLC
// (/dev/serial on a PFC200, a USB adapter's /dev/ttyUSB0, COM3 on Windows), tcp://IP:port (a
// serial-to-Ethernet converter or a gateway) or udp://IP:port (a device that takes datagrams, as
// the command station of a model railway; each read gives one datagram, each write sends one, and
// nobody says whether anyone is there). Nothing here waits: reading gives what has arrived,
// a TCP connection is made in the background, and the scan goes on.
//
// A table of handles lives as long as the program library; its destructor closes what is open
// when the runtime unloads the program (a new upload, the runtime stopping).
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <mutex>
#include <string>

#if defined(_WIN32)
#ifndef _WIN32_WINNT
#define _WIN32_WINNT 0x0601
#endif
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windows.h>
#else
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <poll.h>
#include <sys/socket.h>
#include <termios.h>
#include <unistd.h>
#endif

namespace procerion_serial {

constexpr int PORTS = 16;
constexpr int NAME = 64;

// Results below 0.
constexpr int32_t BAD_SETTINGS = -1;
constexpr int32_t NO_HANDLE = -2;
constexpr int32_t CANNOT_OPEN = -3;
constexpr int32_t LOST = -4;
constexpr int32_t TAKEN = -5;
constexpr int32_t NOT_OPEN = -6;

struct Port {
    bool used = false;
    bool tcp = false;
    bool udp = false;
    bool connected = false;
    char name[NAME] = {0};
#if defined(_WIN32)
    HANDLE file = INVALID_HANDLE_VALUE;
    SOCKET socket = INVALID_SOCKET;
#else
    int fd = -1;
#endif
};

Port ports[PORTS];
std::mutex table;
thread_local std::string last_error;

void fail(const std::string &text) { last_error = text; }

#if defined(_WIN32)
std::string system_text(DWORD code) {
    char buffer[256] = {0};
    FormatMessageA(FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS, nullptr, code, 0,
                   buffer, sizeof buffer, nullptr);
    std::string text(buffer);
    while (!text.empty() && (text.back() == '\n' || text.back() == '\r' || text.back() == '.')) {
        text.pop_back();
    }
    return text;
}

bool winsock() {
    static bool started = [] {
        WSADATA data;
        return WSAStartup(MAKEWORD(2, 2), &data) == 0;
    }();
    return started;
}
#else
std::string system_text(int code) { return std::strerror(code); }
#endif

void close_port(Port &port) {
#if defined(_WIN32)
    if (port.file != INVALID_HANDLE_VALUE) CloseHandle(port.file);
    if (port.socket != INVALID_SOCKET) closesocket(port.socket);
    port.file = INVALID_HANDLE_VALUE;
    port.socket = INVALID_SOCKET;
#else
    if (port.fd >= 0) ::close(port.fd);
    port.fd = -1;
#endif
    port.used = false;
    port.tcp = false;
    port.udp = false;
    port.connected = false;
    port.name[0] = 0;
}

struct Closer {
    ~Closer() {
        std::lock_guard<std::mutex> lock(table);
        for (Port &port : ports) {
            if (port.used) close_port(port);
        }
    }
} closer;

Port *find(int32_t handle) {
    if (handle < 0 || handle >= PORTS || !ports[handle].used) return nullptr;
    return &ports[handle];
}

// tcp://192.0.2.20:4001 or udp://… → address and port; a name is refused (looking it up could take seconds).
bool net_address(const char *text, sockaddr_in &address) {
    std::string rest(text + 6);
    const auto colon = rest.rfind(':');
    if (colon == std::string::npos) return false;
    const std::string host = rest.substr(0, colon);
    const long port = std::strtol(rest.c_str() + colon + 1, nullptr, 10);
    if (port <= 0 || port > 65535) return false;
    std::memset(&address, 0, sizeof address);
    address.sin_family = AF_INET;
    address.sin_port = htons(static_cast<uint16_t>(port));
    return inet_pton(AF_INET, host.c_str(), &address.sin_addr) == 1;
}

int32_t open_net(Port &port, const char *text, bool udp) {
    sockaddr_in address;
    if (!net_address(text, address)) {
        const std::string kind = udp ? "udp" : "tcp";
        fail(std::string(text) + ": " + kind + ":// needs an IPv4 address and a port, as " + kind +
             "://192.0.2.20:4001");
        return BAD_SETTINGS;
    }
#if defined(_WIN32)
    if (!winsock()) {
        fail("Windows sockets cannot be started");
        return CANNOT_OPEN;
    }
    SOCKET s = ::socket(AF_INET, udp ? SOCK_DGRAM : SOCK_STREAM, udp ? IPPROTO_UDP : IPPROTO_TCP);
    if (s == INVALID_SOCKET) {
        fail(system_text(WSAGetLastError()));
        return CANNOT_OPEN;
    }
    u_long on = 1;
    ioctlsocket(s, FIONBIO, &on);
    if (::connect(s, reinterpret_cast<sockaddr *>(&address), sizeof address) != 0 &&
        WSAGetLastError() != WSAEWOULDBLOCK) {
        fail(std::string(text) + ": " + system_text(WSAGetLastError()));
        closesocket(s);
        return CANNOT_OPEN;
    }
    port.socket = s;
#else
#if defined(SOCK_NONBLOCK) && defined(SOCK_CLOEXEC)
    int s = ::socket(AF_INET, (udp ? SOCK_DGRAM : SOCK_STREAM) | SOCK_NONBLOCK | SOCK_CLOEXEC, 0);
#else
    // macOS has no SOCK_NONBLOCK/SOCK_CLOEXEC: the same with fcntl.
    int s = ::socket(AF_INET, udp ? SOCK_DGRAM : SOCK_STREAM, 0);
    if (s >= 0 && (::fcntl(s, F_SETFL, ::fcntl(s, F_GETFL) | O_NONBLOCK) != 0 ||
                   ::fcntl(s, F_SETFD, FD_CLOEXEC) != 0)) {
        fail(system_text(errno));
        ::close(s);
        return CANNOT_OPEN;
    }
#endif
    if (s < 0) {
        fail(system_text(errno));
        return CANNOT_OPEN;
    }
    if (::connect(s, reinterpret_cast<sockaddr *>(&address), sizeof address) != 0 &&
        errno != EINPROGRESS) {
        fail(std::string(text) + ": " + system_text(errno));
        ::close(s);
        return CANNOT_OPEN;
    }
    port.fd = s;
#endif
    // Connecting a UDP socket only chooses whom it talks to: it is ready at once.
    port.tcp = !udp;
    port.udp = udp;
    port.connected = udp;
    return 0;
}

int32_t open_serial(Port &port, const char *name, int32_t baud, int32_t parity, int32_t data_bits,
                    int32_t stop_bits) {
#if defined(_WIN32)
    std::string path = std::strncmp(name, "\\\\.\\", 4) == 0 ? name : std::string("\\\\.\\") + name;
    HANDLE file = CreateFileA(path.c_str(), GENERIC_READ | GENERIC_WRITE, 0, nullptr, OPEN_EXISTING,
                              0, nullptr);
    if (file == INVALID_HANDLE_VALUE) {
        fail(std::string(name) + ": " + system_text(GetLastError()));
        return CANNOT_OPEN;
    }
    DCB dcb;
    std::memset(&dcb, 0, sizeof dcb);
    dcb.DCBlength = sizeof dcb;
    if (!GetCommState(file, &dcb)) {
        fail(std::string(name) + ": " + system_text(GetLastError()));
        CloseHandle(file);
        return CANNOT_OPEN;
    }
    dcb.BaudRate = static_cast<DWORD>(baud);
    dcb.ByteSize = static_cast<BYTE>(data_bits);
    dcb.Parity = parity == 1 ? ODDPARITY : parity == 2 ? EVENPARITY : NOPARITY;
    dcb.StopBits = stop_bits == 2 ? TWOSTOPBITS : ONESTOPBIT;
    dcb.fBinary = TRUE;
    dcb.fParity = parity != 0;
    dcb.fOutxCtsFlow = FALSE;
    dcb.fOutxDsrFlow = FALSE;
    dcb.fDtrControl = DTR_CONTROL_ENABLE;
    dcb.fRtsControl = RTS_CONTROL_ENABLE;
    dcb.fOutX = FALSE;
    dcb.fInX = FALSE;
    COMMTIMEOUTS timeouts = {MAXDWORD, 0, 0, 0, 1000};
    if (!SetCommState(file, &dcb) || !SetCommTimeouts(file, &timeouts)) {
        fail(std::string(name) + ": " + system_text(GetLastError()));
        CloseHandle(file);
        return BAD_SETTINGS;
    }
    PurgeComm(file, PURGE_RXCLEAR | PURGE_TXCLEAR);
    port.file = file;
#else
    speed_t speed;
    switch (baud) {
        case 300: speed = B300; break;
        case 1200: speed = B1200; break;
        case 2400: speed = B2400; break;
        case 4800: speed = B4800; break;
        case 9600: speed = B9600; break;
        case 19200: speed = B19200; break;
        case 38400: speed = B38400; break;
        case 57600: speed = B57600; break;
        case 115200: speed = B115200; break;
        default:
            fail(std::to_string(baud) + " baud: 300, 1200, 2400, 4800, 9600, 19200, 38400, 57600 or 115200");
            return BAD_SETTINGS;
    }
    int fd = ::open(name, O_RDWR | O_NOCTTY | O_NONBLOCK | O_CLOEXEC);
    if (fd < 0) {
        fail(std::string(name) + ": " + system_text(errno));
        return CANNOT_OPEN;
    }
    termios tio;
    if (tcgetattr(fd, &tio) != 0) {
        fail(std::string(name) + ": " + system_text(errno));
        ::close(fd);
        return CANNOT_OPEN;
    }
    cfmakeraw(&tio);
    tio.c_cflag &= ~(CSIZE | PARENB | PARODD | CSTOPB | CRTSCTS);
    tio.c_cflag |= CLOCAL | CREAD;
    tio.c_cflag |= data_bits == 5 ? CS5 : data_bits == 6 ? CS6 : data_bits == 7 ? CS7 : CS8;
    if (parity == 1) tio.c_cflag |= PARENB | PARODD;
    if (parity == 2) tio.c_cflag |= PARENB;
    if (stop_bits == 2) tio.c_cflag |= CSTOPB;
    tio.c_iflag &= ~(IXON | IXOFF | IXANY);
    tio.c_cc[VMIN] = 0;
    tio.c_cc[VTIME] = 0;
    cfsetispeed(&tio, speed);
    cfsetospeed(&tio, speed);
    if (tcsetattr(fd, TCSANOW, &tio) != 0) {
        fail(std::string(name) + ": " + system_text(errno));
        ::close(fd);
        return BAD_SETTINGS;
    }
    tcflush(fd, TCIOFLUSH);
    port.fd = fd;
#endif
    port.connected = true;
    return 0;
}

// Whether a TCP connection started in the background is made; a negative result when it failed.
int32_t check_connected(Port &port) {
    if (port.connected) return 1;
#if defined(_WIN32)
    fd_set write_set, error_set;
    FD_ZERO(&write_set);
    FD_ZERO(&error_set);
    FD_SET(port.socket, &write_set);
    FD_SET(port.socket, &error_set);
    timeval zero = {0, 0};
    if (select(0, nullptr, &write_set, &error_set, &zero) <= 0) return 0;
    int error = 0;
    int length = sizeof error;
    getsockopt(port.socket, SOL_SOCKET, SO_ERROR, reinterpret_cast<char *>(&error), &length);
    if (FD_ISSET(port.socket, &error_set) || error != 0) {
        fail(std::string(port.name) + ": " + system_text(error ? error : WSAECONNREFUSED));
        return LOST;
    }
#else
    pollfd poll_fd = {port.fd, POLLOUT, 0};
    if (::poll(&poll_fd, 1, 0) <= 0) return 0;
    int error = 0;
    socklen_t length = sizeof error;
    getsockopt(port.fd, SOL_SOCKET, SO_ERROR, &error, &length);
    if (error != 0) {
        fail(std::string(port.name) + ": " + system_text(error));
        return LOST;
    }
    int on = 1;
    setsockopt(port.fd, IPPROTO_TCP, TCP_NODELAY, &on, sizeof on);
#endif
    port.connected = true;
    return 1;
}

}  // namespace procerion_serial

// The library declares these inside its function block. The standard puts such a declaration in
// the nearest namespace (strucpp); MSVC puts it in the global one. Both are defined: the global
// ones here, and strucpp forwards to them below.

// Opens a port; the handle (0 or more) or a negative error. Parity 0 none, 1 odd, 2 even.
int32_t procerion_serial_open(const char *name, int32_t baud, int32_t parity, int32_t data_bits,
                              int32_t stop_bits) {
    using namespace procerion_serial;
    if (!name || !name[0] || std::strlen(name) >= NAME) {
        fail("no port");
        return BAD_SETTINGS;
    }
    const bool udp = std::strncmp(name, "udp://", 6) == 0;
    const bool net = udp || std::strncmp(name, "tcp://", 6) == 0;
    if (!net && (data_bits < 5 || data_bits > 8 || parity < 0 || parity > 2 || stop_bits < 1 ||
                 stop_bits > 2)) {
        fail("5–8 data bits, parity 0 (none), 1 (odd) or 2 (even), 1 or 2 stop bits");
        return BAD_SETTINGS;
    }
    std::lock_guard<std::mutex> lock(table);
    for (Port &port : ports) {
        if (port.used && std::strcmp(port.name, name) == 0) {
            fail(std::string(name) + " is open in another block");
            return TAKEN;
        }
    }
    for (int32_t i = 0; i < PORTS; ++i) {
        Port &port = ports[i];
        if (port.used) continue;
        const int32_t result =
            net ? open_net(port, name, udp) : open_serial(port, name, baud, parity, data_bits, stop_bits);
        if (result < 0) {
            close_port(port);
            return result;
        }
        port.used = true;
        std::strncpy(port.name, name, NAME - 1);
        return i;
    }
    fail("more than 16 ports are open");
    return NO_HANDLE;
}

// 1 ready, 0 still connecting (TCP), or a negative error.
int32_t procerion_serial_state(int32_t handle) {
    using namespace procerion_serial;
    Port *port = find(handle);
    if (!port) return NOT_OPEN;
    return check_connected(*port);
}

// What has arrived, at most `size` bytes: the count (0 for nothing), or a negative error.
int32_t procerion_serial_read(int32_t handle, uint8_t *buffer, int32_t size) {
    using namespace procerion_serial;
    Port *port = find(handle);
    if (!port) return NOT_OPEN;
    if (size <= 0) return 0;
    const int32_t state = check_connected(*port);
    if (state <= 0) return state;
#if defined(_WIN32)
    if (port->udp) {
        const int n = recv(port->socket, reinterpret_cast<char *>(buffer), size, 0);
        if (n >= 0) return n;
        const int error = WSAGetLastError();
        if (error == WSAEMSGSIZE) return size;
        // The other machine said that nobody listens there; it may come later.
        if (error == WSAEWOULDBLOCK || error == WSAECONNRESET || error == WSAENETRESET) return 0;
        fail(std::string(port->name) + ": " + system_text(error));
        return LOST;
    }
    if (port->tcp) {
        const int n = recv(port->socket, reinterpret_cast<char *>(buffer), size, 0);
        if (n > 0) return n;
        if (n == 0) {
            fail(std::string(port->name) + ": the other side closed the connection");
            return LOST;
        }
        if (WSAGetLastError() == WSAEWOULDBLOCK) return 0;
        fail(std::string(port->name) + ": " + system_text(WSAGetLastError()));
        return LOST;
    }
    DWORD n = 0;
    if (!ReadFile(port->file, buffer, static_cast<DWORD>(size), &n, nullptr)) {
        fail(std::string(port->name) + ": " + system_text(GetLastError()));
        return LOST;
    }
    return static_cast<int32_t>(n);
#else
    const ssize_t n = ::read(port->fd, buffer, static_cast<size_t>(size));
    if (n > 0) return static_cast<int32_t>(n);
    if (n == 0 && port->tcp) {
        fail(std::string(port->name) + ": the other side closed the connection");
        return LOST;
    }
    if (n == 0 || errno == EAGAIN || errno == EWOULDBLOCK || errno == EINTR) return 0;
    // The other machine said that nobody listens there; it may come later.
    if (port->udp && errno == ECONNREFUSED) return 0;
    fail(std::string(port->name) + ": " + system_text(errno));
    return LOST;
#endif
}

// Sends `size` bytes: the count taken (all of them, unless the line's buffer is full), or a
// negative error.
int32_t procerion_serial_write(int32_t handle, const uint8_t *buffer, int32_t size) {
    using namespace procerion_serial;
    Port *port = find(handle);
    if (!port) return NOT_OPEN;
    if (size <= 0) return 0;
    const int32_t state = check_connected(*port);
    if (state <= 0) return state;
#if defined(_WIN32)
    if (port->udp) {
        const int n = send(port->socket, reinterpret_cast<const char *>(buffer), size, 0);
        if (n >= 0) return n;
        const int error = WSAGetLastError();
        if (error == WSAECONNRESET || error == WSAENETRESET) return size;
        if (error == WSAEWOULDBLOCK) return 0;
        fail(std::string(port->name) + ": " + system_text(error));
        return LOST;
    }
    if (port->tcp) {
        const int n = send(port->socket, reinterpret_cast<const char *>(buffer), size, 0);
        if (n >= 0) return n;
        if (WSAGetLastError() == WSAEWOULDBLOCK) return 0;
        fail(std::string(port->name) + ": " + system_text(WSAGetLastError()));
        return LOST;
    }
    DWORD n = 0;
    if (!WriteFile(port->file, buffer, static_cast<DWORD>(size), &n, nullptr)) {
        fail(std::string(port->name) + ": " + system_text(GetLastError()));
        return LOST;
    }
    return static_cast<int32_t>(n);
#else
    const ssize_t n = port->tcp || port->udp
                                ? ::send(port->fd, buffer, static_cast<size_t>(size), MSG_NOSIGNAL)
                                : ::write(port->fd, buffer, static_cast<size_t>(size));
    if (n >= 0) return static_cast<int32_t>(n);
    if (port->udp && errno == ECONNREFUSED) return size;
    if (errno == EAGAIN || errno == EWOULDBLOCK || errno == EINTR) return 0;
    fail(std::string(port->name) + ": " + system_text(errno));
    return LOST;
#endif
}

int32_t procerion_serial_close(int32_t handle) {
    using namespace procerion_serial;
    std::lock_guard<std::mutex> lock(table);
    Port *port = find(handle);
    if (!port) return NOT_OPEN;
    close_port(*port);
    return 0;
}

// The text of the calling thread's last error, cut to `size` - 1 characters.
void procerion_serial_error(char *out, int32_t size) {
    if (!out || size <= 0) return;
    std::snprintf(out, static_cast<size_t>(size), "%s", procerion_serial::last_error.c_str());
}

namespace strucpp {
int32_t procerion_serial_open(const char *name, int32_t baud, int32_t parity, int32_t data_bits, int32_t stop_bits) { return ::procerion_serial_open(name, baud, parity, data_bits, stop_bits); }
int32_t procerion_serial_state(int32_t handle) { return ::procerion_serial_state(handle); }
int32_t procerion_serial_read(int32_t handle, uint8_t *buffer, int32_t size) { return ::procerion_serial_read(handle, buffer, size); }
int32_t procerion_serial_write(int32_t handle, const uint8_t *buffer, int32_t size) { return ::procerion_serial_write(handle, buffer, size); }
int32_t procerion_serial_close(int32_t handle) { return ::procerion_serial_close(handle); }
void procerion_serial_error(char *out, int32_t size) { ::procerion_serial_error(out, size); }
}  // namespace strucpp
