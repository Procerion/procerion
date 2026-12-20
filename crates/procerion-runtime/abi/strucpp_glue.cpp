// Procerion program interface for programs compiled by STruC++ 0.7.0.
//
// Compiled together with STruC++'s generated sources (generated.hpp, configuration.cpp,
// pou_*.cpp, generated_debug.cpp) into one shared library. The STruC++ runtime headers are
// covered by the STruC++ Runtime Library Exception, so the library may be distributed under
// any licence. This file itself is Procerion's.
//
// SPDX-License-Identifier: MIT
#include "generated.hpp"
#include "debug_dispatch.hpp"
#include "defines.h"
#include "procerion_program.h"

#include <atomic>
#include <chrono>
#include <condition_variable>
#include <cstring>
#include <exception>
#include <string>
#include <mutex>
#include <thread>
#if defined(__linux__)
#include <errno.h>
#include <pthread.h>
#include <time.h>
#endif

// Mutexes and semaphores for the program's tasks (IEC 61131-3:2025, 6.9; runtime v0.32.0).
//
// STruC++ 0.7.0 cannot pass a global function block or variable by reference (VAR_IN_OUT,
// REF or a method call on a VAR_GLOBAL instance does not compile), so the variable itself cannot
// be the shared lock. Each task keeps its own MUTEX or SEMA instance from the `sync` library, and
// instances with the same name share one lock here, in a table that lives as long as the program.
//
// On Linux a mutex is a pthread mutex with priority inheritance: the PFC200 has one core and the
// tasks run under SCHED_FIFO, so a task that waited by spinning for a lower one would never let
// it run. Waiting sleeps in steps of 20 ms, so the runtime can end it when it stops.
//
// Results: 1 done, 0 not now (busy and not waited for, or waiting is off), -1 refused (not the
// owner, held by this very thread, no such slot, or the name is taken by the other kind).
namespace procerion_sync {

constexpr int SLOTS = 64;
constexpr int NAME = 64;
constexpr int KIND_MUTEX = 1;
constexpr int KIND_SEMA = 2;

struct Slot {
    char name[NAME] = {0};
    int kind = 0;
#if defined(__linux__)
    pthread_mutex_t lock;
#endif
    // Without pthreads, and for semaphores: a monitor.
    std::mutex guard;
    std::condition_variable changed;
    bool held = false;
    std::thread::id owner;
    long count = 0;
};

Slot slots[SLOTS];
std::mutex table;
// 0: waiting is off (one thread runs every task, or the runtime is stopping or too old);
// otherwise the number of task threads.
std::atomic<int> threads{0};

bool may_wait() { return threads.load() > 1; }

}  // namespace procerion_sync

// The sync library declares these inside its methods. The standard puts such a declaration in
// the nearest namespace (strucpp); MSVC puts it in the global one. Both are defined: the global
// ones here, and strucpp forwards to them below.
int32_t procerion_sync_slot(const char *name, int32_t kind, int32_t initial) {
    using namespace procerion_sync;
    if (!name || !name[0] || (kind != KIND_MUTEX && kind != KIND_SEMA)) return -1;
    std::lock_guard<std::mutex> lock(table);
    for (int i = 0; i < SLOTS; ++i) {
        if (slots[i].kind && std::strncmp(slots[i].name, name, NAME - 1) == 0) {
            return slots[i].kind == kind ? i : -1;
        }
    }
    for (int i = 0; i < SLOTS; ++i) {
        Slot &slot = slots[i];
        if (slot.kind) continue;
        std::strncpy(slot.name, name, NAME - 1);
        slot.count = initial < 0 ? 0 : initial;
#if defined(__linux__)
        if (kind == KIND_MUTEX) {
            pthread_mutexattr_t attr;
            pthread_mutexattr_init(&attr);
            pthread_mutexattr_settype(&attr, PTHREAD_MUTEX_ERRORCHECK);
            pthread_mutexattr_setprotocol(&attr, PTHREAD_PRIO_INHERIT);
            const int failed = pthread_mutex_init(&slot.lock, &attr);
            pthread_mutexattr_destroy(&attr);
            if (failed) return -1;
        }
#endif
        slot.kind = kind;
        return i;
    }
    return -1;
}

int32_t procerion_mutex_lock(int32_t index, int32_t wait) {
    using namespace procerion_sync;
    if (index < 0 || index >= SLOTS || slots[index].kind != KIND_MUTEX) return -1;
    Slot &slot = slots[index];
#if defined(__linux__)
    for (;;) {
        int result;
        if (wait && may_wait()) {
            timespec until;
            clock_gettime(CLOCK_REALTIME, &until);
            until.tv_nsec += 20000000;
            if (until.tv_nsec >= 1000000000) {
                until.tv_sec += 1;
                until.tv_nsec -= 1000000000;
            }
            result = pthread_mutex_timedlock(&slot.lock, &until);
        } else {
            result = pthread_mutex_trylock(&slot.lock);
        }
        if (result == 0) return 1;
        if (result == EDEADLK) return -1;
        if (result == ETIMEDOUT && wait && may_wait()) continue;
        return result == EBUSY || result == ETIMEDOUT ? 0 : -1;
    }
#else
    std::unique_lock<std::mutex> lock(slot.guard);
    if (slot.held && slot.owner == std::this_thread::get_id()) return -1;
    while (slot.held) {
        if (!wait || !may_wait()) return 0;
        slot.changed.wait_for(lock, std::chrono::milliseconds(20));
    }
    slot.held = true;
    slot.owner = std::this_thread::get_id();
    return 1;
#endif
}

int32_t procerion_mutex_unlock(int32_t index) {
    using namespace procerion_sync;
    if (index < 0 || index >= SLOTS || slots[index].kind != KIND_MUTEX) return -1;
    Slot &slot = slots[index];
#if defined(__linux__)
    return pthread_mutex_unlock(&slot.lock) == 0 ? 1 : -1;
#else
    {
        std::lock_guard<std::mutex> lock(slot.guard);
        if (!slot.held || slot.owner != std::this_thread::get_id()) return -1;
        slot.held = false;
    }
    slot.changed.notify_all();
    return 1;
#endif
}

int32_t procerion_sema_acquire(int32_t index, int32_t wait) {
    using namespace procerion_sync;
    if (index < 0 || index >= SLOTS || slots[index].kind != KIND_SEMA) return -1;
    Slot &slot = slots[index];
    std::unique_lock<std::mutex> lock(slot.guard);
    while (slot.count <= 0) {
        if (!wait || !may_wait()) return 0;
        slot.changed.wait_for(lock, std::chrono::milliseconds(20));
    }
    slot.count -= 1;
    return 1;
}

int32_t procerion_sema_release(int32_t index) {
    using namespace procerion_sync;
    if (index < 0 || index >= SLOTS || slots[index].kind != KIND_SEMA) return -1;
    Slot &slot = slots[index];
    {
        std::lock_guard<std::mutex> lock(slot.guard);
        if (slot.count >= 0x7fffffff) return -1;
        slot.count += 1;
    }
    slot.changed.notify_all();
    return 1;
}

namespace strucpp {
int32_t procerion_sync_slot(const char *name, int32_t kind, int32_t initial) { return ::procerion_sync_slot(name, kind, initial); }
int32_t procerion_mutex_lock(int32_t slot, int32_t wait) { return ::procerion_mutex_lock(slot, wait); }
int32_t procerion_mutex_unlock(int32_t slot) { return ::procerion_mutex_unlock(slot); }
int32_t procerion_sema_acquire(int32_t slot, int32_t wait) { return ::procerion_sema_acquire(slot, wait); }
int32_t procerion_sema_release(int32_t slot) { return ::procerion_sema_release(slot); }
}  // namespace strucpp

// generated_debug.cpp refers to this object by name.
strucpp::Configuration_CONFIG0 g_config;

namespace {

struct Task {
    const strucpp::TaskInstance *task;
};

// Tasks across all resources, in declaration order.
const strucpp::TaskInstance *task_at(uint32_t index) {
    uint32_t seen = 0;
    strucpp::ResourceInstance *resources = g_config.get_resources();
    for (size_t r = 0; r < g_config.get_resource_count(); ++r) {
        for (size_t t = 0; t < resources[r].task_count; ++t) {
            if (seen++ == index) return &resources[r].tasks[t];
        }
    }
    return nullptr;
}

// The first fault in the program's code (runtime v0.38.0): an exception thrown by the STruC++
// runtime (array bounds, NULL reference) or by the C++ library. Caught in the task functions,
// so it never unwinds into the runtime, which cannot catch foreign exceptions and would abort.
std::mutex g_fault_guard;
std::string g_fault;
bool g_faulted = false;

void remember_fault(const strucpp::TaskInstance *task, const char *what) {
    std::lock_guard<std::mutex> lock(g_fault_guard);
    if (g_faulted) return;
    g_faulted = true;
    g_fault = std::string("task ") + (task && task->name ? task->name : "?") + ": " +
              (what && *what ? what : "unknown fault");
}

}  // namespace

extern "C" {

PROCERION_EXPORT uint32_t procerion_program_abi(void) { return PROCERION_PROGRAM_ABI; }

PROCERION_EXPORT const char *procerion_program_identity(void) { return PROGRAM_MD5; }

PROCERION_EXPORT uint32_t procerion_task_count(void) {
    uint32_t count = 0;
    strucpp::ResourceInstance *resources = g_config.get_resources();
    for (size_t r = 0; r < g_config.get_resource_count(); ++r) {
        count += static_cast<uint32_t>(resources[r].task_count);
    }
    return count;
}

PROCERION_EXPORT uint32_t procerion_task_info(uint32_t index, const char **name,
                                              int64_t *interval_ns) {
    const strucpp::TaskInstance *task = task_at(index);
    if (!task) return PROCERION_OUT_OF_RANGE;
    if (name) *name = task->name;
    if (interval_ns) *interval_ns = task->interval_ns;
    return PROCERION_OK;
}

PROCERION_EXPORT void procerion_task_run(uint32_t index) {
    const strucpp::TaskInstance *task = task_at(index);
    if (!task) return;
    try {
        for (size_t p = 0; p < task->program_count; ++p) {
            task->programs[p]->run();
        }
    } catch (const std::exception &error) {
        remember_fault(task, error.what());
    } catch (...) {
        remember_fault(task, nullptr);
    }
}

PROCERION_EXPORT uint32_t procerion_take_fault(char *out, uint32_t size) {
    std::lock_guard<std::mutex> lock(g_fault_guard);
    if (!g_faulted) return 0;
    if (out && size > 0) {
        size_t length = g_fault.size() < size - 1 ? g_fault.size() : size - 1;
        std::memcpy(out, g_fault.data(), length);
        out[length] = 0;
    }
    g_faulted = false;
    g_fault.clear();
    return 1;
}

PROCERION_EXPORT uint32_t procerion_threaded(void) {
#ifdef STRUCPP_THREADED
    return 1;
#else
    return 0;
#endif
}

// How many task threads run the program (runtime v0.32.0): with more than one, LOCK and ACQUIRE
// may wait; with one or none (0: stopping) they never do, and waits under way end within 20 ms.
PROCERION_EXPORT void procerion_sync_threads(uint32_t threads) {
    procerion_sync::threads.store(static_cast<int>(threads));
    for (int i = 0; i < procerion_sync::SLOTS; ++i) {
        procerion_sync::Slot &slot = procerion_sync::slots[i];
        if (!slot.kind) continue;
        { std::lock_guard<std::mutex> lock(slot.guard); }
        slot.changed.notify_all();
    }
}

PROCERION_EXPORT int32_t procerion_task_priority(uint32_t index) {
    const strucpp::TaskInstance *task = task_at(index);
    return task ? task->priority : 0;
}

PROCERION_EXPORT void procerion_task_run_at(uint32_t index, int64_t time_ns) {
    const strucpp::TaskInstance *task = task_at(index);
    if (!task) return;
    // TIME() in the task: per thread in a threaded build, so each task keeps the time it was
    // released at while the others run.
    strucpp::__current_time_ns_slot() = time_ns;
    try {
        for (size_t p = 0; p < task->program_count; ++p) {
            task->programs[p]->sync_in();
            task->programs[p]->run();
            task->programs[p]->sync_out();
        }
    } catch (const std::exception &error) {
        remember_fault(task, error.what());
    } catch (...) {
        remember_fault(task, nullptr);
    }
}

PROCERION_EXPORT uint32_t procerion_task_located(uint32_t index, uint32_t program,
                                                 uint32_t *offset, uint32_t *count) {
    const strucpp::TaskInstance *task = task_at(index);
    if (!task || program >= task->program_count || !offset || !count) {
        return PROCERION_OUT_OF_RANGE;
    }
    task->programs[program]->located_range(offset, count);
    return PROCERION_OK;
}

PROCERION_EXPORT uint32_t procerion_located_count(void) { return strucpp::locatedVarsCount; }

PROCERION_EXPORT uint32_t procerion_located_info(uint32_t index, procerion_located *out) {
    if (index >= strucpp::locatedVarsCount || !out) return PROCERION_OUT_OF_RANGE;
    const strucpp::LocatedVar &var = strucpp::locatedVars[index];
    std::memset(out, 0, sizeof(*out));
    out->area = static_cast<uint8_t>(var.area);
    out->size = static_cast<uint8_t>(var.size);
    out->byte_index = var.byte_index;
    out->bit_index = var.bit_index;
    out->pointer = var.pointer;
    return PROCERION_OK;
}

PROCERION_EXPORT uint32_t procerion_variable_read(uint8_t array, uint16_t element,
                                                  uint8_t *dest, uint32_t capacity) {
    uint8_t buffer[512];
    const uint16_t size = strucpp::debug::handle_size(array, element);
    if (size == 0 || size > sizeof(buffer) || size > capacity || !dest) return 0;
    const uint16_t n = strucpp::debug::handle_read(array, element, buffer);
    std::memcpy(dest, buffer, n);
    return n;
}

PROCERION_EXPORT uint32_t procerion_variable_write(uint8_t array, uint16_t element,
                                                   const uint8_t *bytes, uint32_t length) {
    if (length > 0xffff) return PROCERION_BAD_VALUE;
    switch (strucpp::debug::handle_write(array, element, bytes,
                                         static_cast<uint16_t>(length))) {
        case strucpp::debug::STATUS_OK: return PROCERION_OK;
        case strucpp::debug::STATUS_READ_ONLY: return PROCERION_READ_ONLY;
        case strucpp::debug::STATUS_OUT_OF_BOUNDS: return PROCERION_OUT_OF_RANGE;
        default: return PROCERION_BAD_VALUE;
    }
}

#if defined(__ELF__) && !defined(__APPLE__)
// The destructors of the library's static objects are registered with __cxa_atexit under this
// library's __dso_handle. GCC's crtbeginS.o runs them at dlclose with __cxa_finalize; a library
// linked by Zig has no such code, so they stayed registered after the runtime let the library go,
// and exit() called into unmapped memory. The runtime calls this before it unloads the library
// (runtime v0.86.0); a second __cxa_finalize for the same handle finds nothing left to run.
extern void *__dso_handle;
void __cxa_finalize(void *);
PROCERION_EXPORT void procerion_unload(void) { __cxa_finalize(&__dso_handle); }
#endif

}  // extern "C"
