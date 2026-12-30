// Standard functions of IEC 61131-3:2025 that STruC++ (0.7.0, 0.8.1) does not have (runtime v0.32.1; string types ↔ ARRAY OF BYTE and LEN of a WSTRING from v0.33.0).
//
// Included first in every C++ file of a program the Procerion toolchain builds (/FI, -include).
// STruC++ lets a call of a function it does not know through to the C++ unchanged, so these are
// found there. Most of them are generic in the standard (ANY_INT, ANY_REAL, ANY_ELEMENTARY),
// which ST functions written by hand cannot be; templates can.
//
// STruC++ passes the arguments of such a call in the order they are written, names dropped, and
// reads a global into a copy. From v0.34.0 the toolchain therefore rewrites calls with named
// arguments and every SPLIT_ statement before STruC++ sees them (src/std_calls.rs); the SPLIT_
// templates taking references below are kept for C++ written by hand.
//
// SPDX-License-Identifier: MIT OR Apache-2.0
#pragma once

#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <memory>
#include <condition_variable>
#include <mutex>
#include <string>
#include <thread>
#include <stdexcept>
#include <type_traits>

#include "iec_pointer.hpp"
#include "iec_std_lib.hpp"

// MinGW's math.h (Zig's Windows target, runtime v0.69.0) defines the old SVID macro HUGE,
// which would turn a variable of that name into an expression. Nothing here uses it.
#ifdef HUGE
#undef HUGE
#endif

namespace strucpp {
namespace procerion_std {

template <typename T>
using raw = typename std::decay<decltype(iec_unwrap(std::declval<T>()))>::type;

inline bool little_endian() {
    const uint16_t probe = 1;
    uint8_t first;
    std::memcpy(&first, &probe, 1);
    return first == 1;
}

/// The bytes of `value` in the other order.
template <typename V>
V swapped(V value) {
    unsigned char bytes[sizeof(V)];
    std::memcpy(bytes, &value, sizeof(V));
    for (std::size_t i = 0; i < sizeof(V) / 2; ++i) {
        const unsigned char keep = bytes[i];
        bytes[i] = bytes[sizeof(V) - 1 - i];
        bytes[sizeof(V) - 1 - i] = keep;
    }
    std::memcpy(&value, bytes, sizeof(V));
    return value;
}

template <typename T, typename V>
void set(T &target, V value) {
    target = static_cast<raw<T>>(value);
}

/// Year, month and day of a count of days since 1970-01-01 (proleptic Gregorian calendar).
inline void civil(int64_t days, int64_t &year, int64_t &month, int64_t &day) {
    days += 719468;
    const int64_t era = (days >= 0 ? days : days - 146096) / 146097;
    const int64_t of_era = days - era * 146097;
    const int64_t year_of_era = (of_era - of_era / 1460 + of_era / 36524 - of_era / 146096) / 365;
    const int64_t of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    const int64_t m = (5 * of_year + 2) / 153;
    day = of_year - (153 * m + 2) / 5 + 1;
    month = m < 10 ? m + 3 : m - 9;
    year = year_of_era + era * 400 + (month <= 2 ? 1 : 0);
}

inline int64_t floor_mod(int64_t n, int64_t d) {
    const int64_t r = n % d;
    return r < 0 ? r + d : r;
}

// A simulation's clock (runtime v0.96.0): the time the running task was released at.
inline std::atomic<bool> simulated{false};
inline std::atomic<int64_t> simulated_start{0};
inline std::atomic<int64_t> simulated_now{0};

}  // namespace procerion_std

// The PLC's own clock (runtime v0.68.0): seconds since 1970-01-01 00:00:00 UTC, as LINT, for
// comparing with price periods and other times from data sources. Not part of IEC 61131-3.
inline IEC_LINT UTC_SECONDS() {
    if (procerion_std::simulated.load(std::memory_order_relaxed)) {
        return IEC_LINT(static_cast<LINT_t>(
            procerion_std::simulated_now.load(std::memory_order_relaxed)));
    }
    using namespace std::chrono;
    return IEC_LINT(static_cast<LINT_t>(
        duration_cast<seconds>(system_clock::now().time_since_epoch()).count()));
}

// Table 37: endianness conversion. TO_ gives the bytes in that order, FROM_ reads them back.
template <typename T>
procerion_std::raw<T> TO_BIG_ENDIAN(const T &value) {
    const auto v = iec_unwrap(value);
    return procerion_std::little_endian() ? procerion_std::swapped(v) : v;
}
template <typename T>
procerion_std::raw<T> FROM_BIG_ENDIAN(const T &value) {
    return TO_BIG_ENDIAN(value);
}
template <typename T>
procerion_std::raw<T> TO_LITTLE_ENDIAN(const T &value) {
    const auto v = iec_unwrap(value);
    return procerion_std::little_endian() ? v : procerion_std::swapped(v);
}
template <typename T>
procerion_std::raw<T> FROM_LITTLE_ENDIAN(const T &value) {
    return TO_LITTLE_ENDIAN(value);
}

// Table 39: validation. IS_VALID is FALSE for a NaN or an infinity; IS_VALID_BCD is FALSE when a
// digit of the bit string is over 9.
template <typename T>
bool IS_VALID(const T &value) {
    return std::isfinite(static_cast<double>(iec_unwrap(value)));
}
template <typename T>
bool IS_VALID_BCD(const T &value) {
    auto v = static_cast<uint64_t>(iec_unwrap(value));
    for (; v != 0; v >>= 4) {
        if ((v & 0xF) > 9) return false;
    }
    return true;
}

// Table 23: TRUNC to a chosen integer type.
#define PROCERION_TRUNC(NAME, TYPE)                                                    \
    template <typename T>                                                              \
    IEC_##TYPE TRUNC_##NAME(const T &value) {                                          \
        return IEC_##TYPE(static_cast<TYPE##_t>(std::trunc(static_cast<double>(iec_unwrap(value))))); \
    }
PROCERION_TRUNC(SINT, SINT)
PROCERION_TRUNC(INT, INT)
PROCERION_TRUNC(DINT, DINT)
PROCERION_TRUNC(LINT, LINT)
PROCERION_TRUNC(USINT, USINT)
PROCERION_TRUNC(UINT, UINT)
PROCERION_TRUNC(UDINT, UDINT)
PROCERION_TRUNC(ULINT, ULINT)
#undef PROCERION_TRUNC

// Table 17: partial access to bytes, words and double words of a bit string (runtime v0.36.0).
// `w.%B1` reads as PROCERION_PART_B(w, 1) and `w.%B1 := x;` as `w := PROCERION_SET_B(w, 1, x);`,
// rewritten by scripts/st-rewrite.mjs. Part 0 is the least significant.
namespace procerion_std {
template <typename T>
uint64_t part(const T &value, int bits, int index) {
    const auto v = static_cast<uint64_t>(iec_unwrap(value));
    const int shift = bits * index;
    if (index < 0 || shift >= 64) return 0;
    return (v >> shift) & (bits == 64 ? ~uint64_t(0) : ((uint64_t(1) << bits) - 1));
}
template <typename T, typename U>
raw<T> with_part(const T &value, int bits, int index, const U &field) {
    const auto v = static_cast<uint64_t>(iec_unwrap(value));
    const int shift = bits * index;
    if (index < 0 || shift >= 64) return static_cast<raw<T>>(v);
    const uint64_t mask = (bits == 64 ? ~uint64_t(0) : ((uint64_t(1) << bits) - 1)) << shift;
    const uint64_t f = static_cast<uint64_t>(iec_unwrap(field));
    return static_cast<raw<T>>((v & ~mask) | ((f << shift) & mask));
}
}  // namespace procerion_std
template <typename T> IEC_BYTE PROCERION_PART_B(const T &v, int i) { return IEC_BYTE(static_cast<BYTE_t>(procerion_std::part(v, 8, i))); }
template <typename T> IEC_WORD PROCERION_PART_W(const T &v, int i) { return IEC_WORD(static_cast<WORD_t>(procerion_std::part(v, 16, i))); }
template <typename T> IEC_DWORD PROCERION_PART_D(const T &v, int i) { return IEC_DWORD(static_cast<DWORD_t>(procerion_std::part(v, 32, i))); }
template <typename T> IEC_LWORD PROCERION_PART_L(const T &v, int i) { return IEC_LWORD(static_cast<LWORD_t>(procerion_std::part(v, 64, i))); }
template <typename T, typename U> procerion_std::raw<T> PROCERION_SET_B(const T &v, int i, const U &x) { return procerion_std::with_part(v, 8, i, x); }
template <typename T, typename U> procerion_std::raw<T> PROCERION_SET_W(const T &v, int i, const U &x) { return procerion_std::with_part(v, 16, i, x); }
template <typename T, typename U> procerion_std::raw<T> PROCERION_SET_D(const T &v, int i, const U &x) { return procerion_std::with_part(v, 32, i, x); }
template <typename T, typename U> procerion_std::raw<T> PROCERION_SET_L(const T &v, int i, const U &x) { return procerion_std::with_part(v, 64, i, x); }

// UNION (runtime v0.63.0): scripts/st-rewrite.mjs gives a UNION one byte array, ProcerionUnion,
// which all members share from byte 0, little-endian. `v.r` reads as
// PROCERION_UNION_REAL(v.ProcerionUnion, 0) and `v.r := e;` writes as
// `v.ProcerionUnion := PROCERION_UNION_PUT_REAL(v.ProcerionUnion, 0, e);`; the index counts
// elements of an array member from 0. An index outside the storage reads 0 and writes nothing.
namespace procerion_std {
// Defined with the string functions below; declared here because Clang looks a name up where
// the template is defined (two-phase lookup), unlike Visual C++.
template <typename T, typename B>
uint8_t byte_at(const IEC_ARRAY_1D<T, B> &bytes, std::size_t index);

template <typename V, typename T, typename B>
V union_get(const IEC_ARRAY_1D<T, B> &bytes, int64_t index) {
    unsigned char value[sizeof(V)] = {};
    const int64_t at = index * static_cast<int64_t>(sizeof(V));
    if (index >= 0 && at + static_cast<int64_t>(sizeof(V)) <= static_cast<int64_t>(B::size)) {
        for (std::size_t i = 0; i < sizeof(V); ++i) value[i] = byte_at(bytes, static_cast<std::size_t>(at) + i);
    }
    if (!little_endian()) {
        for (std::size_t i = 0; i < sizeof(V) / 2; ++i) std::swap(value[i], value[sizeof(V) - 1 - i]);
    }
    V result;
    std::memcpy(&result, value, sizeof(V));
    return result;
}
template <typename V, typename T, typename B, typename X>
IEC_ARRAY_1D<T, B> union_put(const IEC_ARRAY_1D<T, B> &bytes, int64_t index, const X &x) {
    IEC_ARRAY_1D<T, B> result = bytes;
    const V v = static_cast<V>(iec_unwrap(x));
    unsigned char value[sizeof(V)];
    std::memcpy(value, &v, sizeof(V));
    if (!little_endian()) {
        for (std::size_t i = 0; i < sizeof(V) / 2; ++i) std::swap(value[i], value[sizeof(V) - 1 - i]);
    }
    const int64_t at = index * static_cast<int64_t>(sizeof(V));
    if (index >= 0 && at + static_cast<int64_t>(sizeof(V)) <= static_cast<int64_t>(B::size)) {
        for (std::size_t i = 0; i < sizeof(V); ++i) {
            result[B::lower + at + static_cast<int64_t>(i)] = static_cast<raw<T>>(value[i]);
        }
    }
    return result;
}
}  // namespace procerion_std
#define PROCERION_UNION_MEMBER(TYPE)                                                                \
    template <typename T, typename B>                                                               \
    IEC_##TYPE PROCERION_UNION_##TYPE(const IEC_ARRAY_1D<T, B> &bytes, int64_t index) {           \
        return IEC_##TYPE(procerion_std::union_get<TYPE##_t>(bytes, index));                        \
    }                                                                                               \
    template <typename T, typename B, typename X>                                                   \
    IEC_ARRAY_1D<T, B> PROCERION_UNION_PUT_##TYPE(const IEC_ARRAY_1D<T, B> &bytes, int64_t index, const X &x) { \
        return procerion_std::union_put<TYPE##_t>(bytes, index, x);                                 \
    }
PROCERION_UNION_MEMBER(SINT)
PROCERION_UNION_MEMBER(USINT)
PROCERION_UNION_MEMBER(BYTE)
PROCERION_UNION_MEMBER(INT)
PROCERION_UNION_MEMBER(UINT)
PROCERION_UNION_MEMBER(WORD)
PROCERION_UNION_MEMBER(DINT)
PROCERION_UNION_MEMBER(UDINT)
PROCERION_UNION_MEMBER(DWORD)
PROCERION_UNION_MEMBER(REAL)
PROCERION_UNION_MEMBER(LINT)
PROCERION_UNION_MEMBER(ULINT)
PROCERION_UNION_MEMBER(LWORD)
PROCERION_UNION_MEMBER(LREAL)
#undef PROCERION_UNION_MEMBER
// BOOL takes a byte: any bit set is TRUE, TRUE writes 1.
template <typename T, typename B>
IEC_BOOL PROCERION_UNION_BOOL(const IEC_ARRAY_1D<T, B> &bytes, int64_t index) {
    return IEC_BOOL(procerion_std::union_get<uint8_t>(bytes, index) != 0);
}
template <typename T, typename B, typename X>
IEC_ARRAY_1D<T, B> PROCERION_UNION_PUT_BOOL(const IEC_ARRAY_1D<T, B> &bytes, int64_t index, const X &x) {
    return procerion_std::union_put<uint8_t>(bytes, index, static_cast<uint8_t>(static_cast<bool>(iec_unwrap(x)) ? 1 : 0));
}

// Table 24: BCD conversions (runtime v0.36.0), typed as in the standard: WORD_BCD_TO_INT,
// INT_TO_BCD_WORD and so on for every bit string and integer type. A digit over 9 counts as its
// value (IS_VALID_BCD tells first); a negative number becomes 0, and digits that do not fit the
// bit string are cut.
namespace procerion_std {
inline uint64_t from_bcd(uint64_t value) {
    uint64_t result = 0, scale = 1;
    for (; value != 0; value >>= 4, scale *= 10) result += (value & 0xF) * scale;
    return result;
}
inline uint64_t to_bcd(uint64_t value) {
    uint64_t result = 0;
    for (int shift = 0; value != 0 && shift < 64; value /= 10, shift += 4) result |= (value % 10) << shift;
    return result;
}
template <typename V>
uint64_t non_negative(V value) {
    return std::is_signed<V>::value && value < V(0) ? 0 : static_cast<uint64_t>(value);
}
}  // namespace procerion_std
#define PROCERION_BCD(BITS, INT)                                                           \
    template <typename T>                                                                  \
    IEC_##INT BITS##_BCD_TO_##INT(const T &value) {                                        \
        return IEC_##INT(static_cast<INT##_t>(                                             \
            procerion_std::from_bcd(static_cast<uint64_t>(iec_unwrap(value)))));           \
    }                                                                                      \
    template <typename T>                                                                  \
    IEC_##BITS INT##_TO_BCD_##BITS(const T &value) {                                       \
        return IEC_##BITS(static_cast<BITS##_t>(                                           \
            procerion_std::to_bcd(procerion_std::non_negative(iec_unwrap(value)))));       \
    }
#define PROCERION_BCD_ALL(BITS)                                                            \
    PROCERION_BCD(BITS, SINT) PROCERION_BCD(BITS, INT) PROCERION_BCD(BITS, DINT)           \
    PROCERION_BCD(BITS, LINT) PROCERION_BCD(BITS, USINT) PROCERION_BCD(BITS, UINT)         \
    PROCERION_BCD(BITS, UDINT) PROCERION_BCD(BITS, ULINT)
PROCERION_BCD_ALL(BYTE)
PROCERION_BCD_ALL(WORD)
PROCERION_BCD_ALL(DWORD)
PROCERION_BCD_ALL(LWORD)
#undef PROCERION_BCD_ALL
#undef PROCERION_BCD

// Table 35: time functions STruC++ lacks (ADD_TIME, SUB_TIME, MUL_TIME and DIV_TIME it has).
template <typename A, typename B>
IEC_TOD ADD_TOD_TIME(const A &tod, const B &time) {
    return IEC_TOD(TOD_NORMALIZE(iec_unwrap(tod) + iec_unwrap(time)));
}
template <typename A, typename B>
IEC_DT ADD_DT_TIME(const A &dt, const B &time) {
    return IEC_DT(static_cast<DT_t>(iec_unwrap(dt) + iec_unwrap(time)));
}
template <typename A, typename B>
IEC_TIME SUB_DATE_DATE(const A &a, const B &b) {
    return IEC_TIME(static_cast<TIME_t>((iec_unwrap(a) - iec_unwrap(b)) * IEC_NS_PER_DAY));
}
template <typename A, typename B>
IEC_TOD SUB_TOD_TIME(const A &tod, const B &time) {
    return IEC_TOD(TOD_NORMALIZE(iec_unwrap(tod) - iec_unwrap(time)));
}
template <typename A, typename B>
IEC_TIME SUB_TOD_TOD(const A &a, const B &b) {
    return IEC_TIME(static_cast<TIME_t>(iec_unwrap(a) - iec_unwrap(b)));
}
template <typename A, typename B>
IEC_DT SUB_DT_TIME(const A &dt, const B &time) {
    return IEC_DT(static_cast<DT_t>(iec_unwrap(dt) - iec_unwrap(time)));
}
template <typename A, typename B>
IEC_TIME SUB_DT_DT(const A &a, const B &b) {
    return IEC_TIME(static_cast<TIME_t>(iec_unwrap(a) - iec_unwrap(b)));
}

// Table 36: building dates and times from numbers and taking them apart.
template <typename Y, typename M, typename D>
IEC_DATE CONCAT_DATE(const Y &year, const M &month, const D &day) {
    return DATE_FROM_YMD(static_cast<int>(iec_unwrap(year)), static_cast<int>(iec_unwrap(month)), static_cast<int>(iec_unwrap(day)));
}
template <typename H, typename M, typename S, typename MS>
IEC_TOD CONCAT_TOD(const H &hour, const M &minute, const S &second, const MS &millisecond) {
    return TOD_FROM_HMS(static_cast<int>(iec_unwrap(hour)), static_cast<int>(iec_unwrap(minute)), static_cast<int>(iec_unwrap(second)), static_cast<int>(iec_unwrap(millisecond)));
}
template <typename Y, typename Mo, typename D, typename H, typename Mi, typename S, typename MS>
IEC_DT CONCAT_DT(const Y &year, const Mo &month, const D &day, const H &hour, const Mi &minute, const S &second, const MS &millisecond) {
    return DT_FROM_COMPONENTS(static_cast<int>(iec_unwrap(year)), static_cast<int>(iec_unwrap(month)), static_cast<int>(iec_unwrap(day)),
                              static_cast<int>(iec_unwrap(hour)), static_cast<int>(iec_unwrap(minute)), static_cast<int>(iec_unwrap(second)),
                              static_cast<int>(iec_unwrap(millisecond)));
}
template <typename T, typename Y, typename M, typename D>
void SPLIT_DATE(const T &date, Y &year, M &month, D &day) {
    int64_t y, m, d;
    procerion_std::civil(iec_unwrap(date), y, m, d);
    procerion_std::set(year, y);
    procerion_std::set(month, m);
    procerion_std::set(day, d);
}
template <typename T, typename H, typename M, typename S, typename MS>
void SPLIT_TOD(const T &tod, H &hour, M &minute, S &second, MS &millisecond) {
    const int64_t ns = procerion_std::floor_mod(iec_unwrap(tod), IEC_NS_PER_DAY);
    procerion_std::set(hour, ns / 3600000000000LL);
    procerion_std::set(minute, ns / 60000000000LL % 60);
    procerion_std::set(second, ns / 1000000000LL % 60);
    procerion_std::set(millisecond, ns / 1000000LL % 1000);
}
template <typename T, typename Y, typename Mo, typename D, typename H, typename Mi, typename S, typename MS>
void SPLIT_DT(const T &dt, Y &year, Mo &month, D &day, H &hour, Mi &minute, S &second, MS &millisecond) {
    const int64_t ns = iec_unwrap(dt);
    const int64_t of_day = procerion_std::floor_mod(ns, IEC_NS_PER_DAY);
    SPLIT_DATE(static_cast<int64_t>((ns - of_day) / IEC_NS_PER_DAY), year, month, day);
    SPLIT_TOD(of_day, hour, minute, second, millisecond);
}
// One output of a SPLIT_ function each (runtime v0.34.0). The toolchain rewrites a SPLIT_
// statement into one assignment per output (src/std_calls.rs), so named outputs (`YEAR => y`)
// and globals work, which a call through references cannot give in STruC++.
namespace procerion_std {
template <typename T>
int64_t date_part(const T &date, int part) {
    int64_t y, m, d;
    civil(iec_unwrap(date), y, m, d);
    return part == 0 ? y : part == 1 ? m : d;
}
template <typename T>
int64_t tod_part(const T &tod, int part) {
    const int64_t ns = floor_mod(iec_unwrap(tod), IEC_NS_PER_DAY);
    switch (part) {
        case 0: return ns / 3600000000000LL;
        case 1: return ns / 60000000000LL % 60;
        case 2: return ns / 1000000000LL % 60;
        default: return ns / 1000000LL % 1000;
    }
}
template <typename T>
int64_t dt_part(const T &dt, int part) {
    const int64_t ns = iec_unwrap(dt);
    const int64_t of_day = floor_mod(ns, IEC_NS_PER_DAY);
    return part < 3 ? date_part((ns - of_day) / IEC_NS_PER_DAY, part) : tod_part(of_day, part - 3);
}
}  // namespace procerion_std
template <typename T> int64_t PROCERION_SPLIT_DATE_YEAR(const T &v) { return procerion_std::date_part(v, 0); }
template <typename T> int64_t PROCERION_SPLIT_DATE_MONTH(const T &v) { return procerion_std::date_part(v, 1); }
template <typename T> int64_t PROCERION_SPLIT_DATE_DAY(const T &v) { return procerion_std::date_part(v, 2); }
template <typename T> int64_t PROCERION_SPLIT_TOD_HOUR(const T &v) { return procerion_std::tod_part(v, 0); }
template <typename T> int64_t PROCERION_SPLIT_TOD_MINUTE(const T &v) { return procerion_std::tod_part(v, 1); }
template <typename T> int64_t PROCERION_SPLIT_TOD_SECOND(const T &v) { return procerion_std::tod_part(v, 2); }
template <typename T> int64_t PROCERION_SPLIT_TOD_MILLISECOND(const T &v) { return procerion_std::tod_part(v, 3); }
template <typename T> int64_t PROCERION_SPLIT_DT_YEAR(const T &v) { return procerion_std::dt_part(v, 0); }
template <typename T> int64_t PROCERION_SPLIT_DT_MONTH(const T &v) { return procerion_std::dt_part(v, 1); }
template <typename T> int64_t PROCERION_SPLIT_DT_DAY(const T &v) { return procerion_std::dt_part(v, 2); }
template <typename T> int64_t PROCERION_SPLIT_DT_HOUR(const T &v) { return procerion_std::dt_part(v, 3); }
template <typename T> int64_t PROCERION_SPLIT_DT_MINUTE(const T &v) { return procerion_std::dt_part(v, 4); }
template <typename T> int64_t PROCERION_SPLIT_DT_SECOND(const T &v) { return procerion_std::dt_part(v, 5); }
template <typename T> int64_t PROCERION_SPLIT_DT_MILLISECOND(const T &v) { return procerion_std::dt_part(v, 6); }

/// 0 is Sunday, 6 Saturday; 1970-01-01 was a Thursday.
template <typename T>
int DAY_OF_WEEK(const T &date) {
    return static_cast<int>(procerion_std::floor_mod(iec_unwrap(date) + 4, 7));
}

// 6.6.2.5.8, figures 13–14: string types to ARRAY OF BYTE and back (runtime v0.33.0).
// The standard's figures are not at hand; the rules here are Procerion's (docs/IEC61131-3.md):
//   * STRING gives its characters' bytes as stored, WSTRING its UTF-16 code units, two bytes
//     each with the low byte first (the memory order on x86 and ARM).
//   * The bytes fill the array from its lower bound; bytes past its end are dropped and the
//     elements after the text are 0.
//   * Back to a string, the text ends at the first 0 (a 0x0000 code unit for WSTRING) or at the
//     end of the array; a lone last byte of a WSTRING is left out. The result is as long as the
//     array allows and is shortened to the target string's length on assignment.
// USTRING (UTF-8) does not exist in STruC++ 0.7.0 or 0.8.1, so its two functions are not here.
namespace procerion_std {

template <std::size_t N>
const IECString<N> &text(const IECString<N> &value) { return value; }
template <std::size_t N>
IECString<N> text(const IECStringVar<N> &value) { return value.get(); }
inline IECString<> text(const char *value) { return IECString<>(value); }
template <std::size_t N>
const IECWString<N> &wide(const IECWString<N> &value) { return value; }
template <std::size_t N>
IECWString<N> wide(const IECWStringVar<N> &value) { return value.get(); }
inline IECWString<> wide(const char16_t *value) { return IECWString<>(value); }

/// The bytes of a string until they are assigned to an array, whose size decides how many
/// are kept. `S` is the string type the bytes came from.
template <typename S>
struct string_bytes {
    S value;
    std::size_t byte_count() const { return value.length() * sizeof(typename S::value_type); }
    uint8_t byte(std::size_t index) const {
        const auto unit = static_cast<uint32_t>(value[index / sizeof(typename S::value_type)]);
        return static_cast<uint8_t>(unit >> (8 * (index % sizeof(typename S::value_type))));
    }
    template <typename T, typename B>
    operator IEC_ARRAY_1D<T, B>() const {
        IEC_ARRAY_1D<T, B> result;
        const std::size_t count = byte_count();
        for (std::size_t i = 0; i < B::size; ++i) {
            result[B::lower + static_cast<int64_t>(i)] = static_cast<raw<T>>(i < count ? byte(i) : 0);
        }
        return result;
    }
};

template <typename T, typename B>
uint8_t byte_at(const IEC_ARRAY_1D<T, B> &bytes, std::size_t index) {
    return static_cast<uint8_t>(iec_unwrap(bytes[B::lower + static_cast<int64_t>(index)]));
}

}  // namespace procerion_std

template <typename S>
auto STRING_TO_ARRAY_OF_BYTE(const S &value) {
    using Text = typename std::decay<decltype(procerion_std::text(value))>::type;
    return procerion_std::string_bytes<Text>{procerion_std::text(value)};
}
template <typename S>
auto WSTRING_TO_ARRAY_OF_BYTE(const S &value) {
    using Text = typename std::decay<decltype(procerion_std::wide(value))>::type;
    return procerion_std::string_bytes<Text>{procerion_std::wide(value)};
}
template <typename T, typename B>
IECString<B::size> ARRAY_OF_BYTE_TO_STRING(const IEC_ARRAY_1D<T, B> &bytes) {
    char characters[B::size + 1];
    std::size_t length = 0;
    while (length < B::size && procerion_std::byte_at(bytes, length) != 0) {
        characters[length] = static_cast<char>(procerion_std::byte_at(bytes, length));
        ++length;
    }
    return IECString<B::size>(characters, length);
}
template <typename T, typename B>
IECWString<(B::size / 2 > 0 ? B::size / 2 : 1)> ARRAY_OF_BYTE_TO_WSTRING(const IEC_ARRAY_1D<T, B> &bytes) {
    constexpr std::size_t units = B::size / 2 > 0 ? B::size / 2 : 1;
    char16_t characters[units + 1];
    std::size_t length = 0;
    while (length < B::size / 2) {
        const auto unit = static_cast<char16_t>(procerion_std::byte_at(bytes, 2 * length) | (procerion_std::byte_at(bytes, 2 * length + 1) << 8));
        if (unit == 0) break;
        characters[length++] = unit;
    }
    return IECWString<units>(characters, length);
}

// Table 34: LEN of a WSTRING, which STruC++ 0.7.0 and 0.8.1 only have for STRING.
template <std::size_t N>
size_t LEN(const IECWString<N> &value) noexcept { return value.length(); }
template <std::size_t N>
size_t LEN(const IECWStringVar<N> &value) noexcept { return value.get().length(); }

// Table 34: LEN_MAX, the most characters the string variable can hold (runtime v0.36.0).
template <std::size_t N>
INT_t LEN_MAX(const IECString<N> &) noexcept { return static_cast<INT_t>(N); }
template <std::size_t N>
INT_t LEN_MAX(const IECStringVar<N> &) noexcept { return static_cast<INT_t>(N); }
template <std::size_t N>
INT_t LEN_MAX(const IECVar<IECString<N>> &) noexcept { return static_cast<INT_t>(N); }
template <std::size_t N>
INT_t LEN_MAX(const IECWString<N> &) noexcept { return static_cast<INT_t>(N); }
template <std::size_t N>
INT_t LEN_MAX(const IECWStringVar<N> &) noexcept { return static_cast<INT_t>(N); }

// Table 34: CONCAT (runtime v0.40.0). STruC++ gives the result the length of the longer argument,
// so CONCAT of two STRING[10] lost the second one; the rewrite calls this instead, which holds
// both, at least 254 characters as the default STRING. Other arguments go to STruC++'s CONCAT.
namespace procerion_std {
template <typename T> struct string_kind {
    static constexpr bool known = false, wide = false; static constexpr std::size_t size = 0;
};
template <std::size_t N> struct string_kind<IECString<N>> {
    static constexpr bool known = true, wide = false; static constexpr std::size_t size = N;
    static const IECString<N> &of(const IECString<N> &v) { return v; }
};
template <std::size_t N> struct string_kind<IECStringVar<N>> {
    static constexpr bool known = true, wide = false; static constexpr std::size_t size = N;
    static IECString<N> of(const IECStringVar<N> &v) { return v.get(); }
};
template <std::size_t N> struct string_kind<IECVar<IECString<N>>> {
    static constexpr bool known = true, wide = false; static constexpr std::size_t size = N;
    static IECString<N> of(const IECVar<IECString<N>> &v) { return static_cast<IECString<N>>(v); }
};
template <std::size_t N> struct string_kind<IECWString<N>> {
    static constexpr bool known = true, wide = true; static constexpr std::size_t size = N;
    static const IECWString<N> &of(const IECWString<N> &v) { return v; }
};
template <std::size_t N> struct string_kind<IECWStringVar<N>> {
    static constexpr bool known = true, wide = true; static constexpr std::size_t size = N;
    static IECWString<N> of(const IECWStringVar<N> &v) { return v.get(); }
};
template <std::size_t N> struct string_kind<char[N]> {
    static constexpr bool known = true, wide = false; static constexpr std::size_t size = N - 1;
    static IECString<N - 1> of(const char (&v)[N]) { return IECString<N - 1>(v); }
};
template <std::size_t N> struct string_kind<char16_t[N]> {
    static constexpr bool known = true, wide = true; static constexpr std::size_t size = N - 1;
    static IECWString<N - 1> of(const char16_t (&v)[N]) { return IECWString<N - 1>(v); }
};
constexpr std::size_t joined(std::size_t a, std::size_t b) {
    return a + b < 254 ? a + b : (a > 254 ? (a > b ? a : b) : (b > 254 ? b : 254));
}
}  // namespace procerion_std

template <typename A, typename B>
auto PROCERION_CONCAT(const A &a, const B &b) {
    using TA = procerion_std::string_kind<A>;
    using TB = procerion_std::string_kind<B>;
    if constexpr (TA::known && TB::known && TA::wide == TB::wide) {
        constexpr std::size_t size = procerion_std::joined(TA::size, TB::size);
        if constexpr (TA::wide) {
            IECWString<size> result(TA::of(a));
            result.append(TB::of(b));
            return result;
        } else {
            IECString<size> result(TA::of(a));
            result.append(TB::of(b));
            return result;
        }
    } else {
        return CONCAT(a, b);
    }
}

// Tables 10 and 27: CHAR and WCHAR (runtime v0.40.0). The toolchain's rewrite declares them as
// STRING[1] and WSTRING[1], so a character is a string of one and the character 0 is an empty
// string. These convert between characters, their codes and strings. A WCHAR above 16#FF has
// no CHAR and becomes '?'.
namespace procerion_std {
template <std::size_t N>
uint32_t code(const IECString<N> &value) { return value.length() ? static_cast<uint8_t>(value[0]) : 0; }
template <std::size_t N>
uint32_t code(const IECStringVar<N> &value) { return code(value.get()); }
template <std::size_t N>
uint32_t code(const IECWString<N> &value) { return value.length() ? static_cast<uint16_t>(value[0]) : 0; }
template <std::size_t N>
uint32_t code(const IECWStringVar<N> &value) { return code(value.get()); }
inline uint32_t code(const char *value) { return static_cast<uint8_t>(value[0]); }
inline uint32_t code(const char16_t *value) { return static_cast<uint16_t>(value[0]); }
inline IECString<1> character(uint32_t value) {
    const char one[2] = {static_cast<char>(value), 0};
    return value ? IECString<1>(one, 1) : IECString<1>();
}
inline IECWString<1> wide_character(uint32_t value) {
    const char16_t one[2] = {static_cast<char16_t>(value), 0};
    return value ? IECWString<1>(one, 1) : IECWString<1>();
}
}  // namespace procerion_std

#define PROCERION_FROM_CHARACTER(FROM, TYPE)                                     \
    template <typename S>                                                        \
    IEC_##TYPE FROM##_TO_##TYPE(const S &value) {                                \
        return IEC_##TYPE(static_cast<TYPE##_t>(procerion_std::code(value)));    \
    }
PROCERION_FROM_CHARACTER(CHAR, BYTE)
PROCERION_FROM_CHARACTER(CHAR, USINT)
PROCERION_FROM_CHARACTER(CHAR, SINT)
PROCERION_FROM_CHARACTER(CHAR, WORD)
PROCERION_FROM_CHARACTER(CHAR, UINT)
PROCERION_FROM_CHARACTER(CHAR, INT)
PROCERION_FROM_CHARACTER(CHAR, DWORD)
PROCERION_FROM_CHARACTER(CHAR, UDINT)
PROCERION_FROM_CHARACTER(CHAR, DINT)
PROCERION_FROM_CHARACTER(WCHAR, WORD)
PROCERION_FROM_CHARACTER(WCHAR, UINT)
PROCERION_FROM_CHARACTER(WCHAR, INT)
PROCERION_FROM_CHARACTER(WCHAR, DWORD)
PROCERION_FROM_CHARACTER(WCHAR, UDINT)
PROCERION_FROM_CHARACTER(WCHAR, DINT)
#undef PROCERION_FROM_CHARACTER

#define PROCERION_TO_CHARACTER(TYPE, LIMIT)                                                    \
    template <typename V>                                                                      \
    IECString<1> TYPE##_TO_CHAR(const V &value) {                                              \
        return procerion_std::character(static_cast<uint32_t>(iec_unwrap(value)) & LIMIT);    \
    }                                                                                          \
    template <typename V>                                                                      \
    IECWString<1> TYPE##_TO_WCHAR(const V &value) {                                            \
        return procerion_std::wide_character(static_cast<uint32_t>(iec_unwrap(value)) & 0xFFFF); \
    }
PROCERION_TO_CHARACTER(BYTE, 0xFF)
PROCERION_TO_CHARACTER(USINT, 0xFF)
PROCERION_TO_CHARACTER(WORD, 0xFF)
PROCERION_TO_CHARACTER(UINT, 0xFF)
PROCERION_TO_CHARACTER(DWORD, 0xFF)
PROCERION_TO_CHARACTER(UDINT, 0xFF)
#undef PROCERION_TO_CHARACTER

template <typename S>
IECWString<1> CHAR_TO_WCHAR(const S &value) { return procerion_std::wide_character(procerion_std::code(value)); }
template <typename S>
IECString<1> WCHAR_TO_CHAR(const S &value) {
    const uint32_t unit = procerion_std::code(value);
    return procerion_std::character(unit <= 0xFF ? unit : '?');
}
template <typename S>
IECString<1> CHAR_TO_STRING(const S &value) { return procerion_std::character(procerion_std::code(value)); }
template <typename S>
IECWString<1> WCHAR_TO_WSTRING(const S &value) { return procerion_std::wide_character(procerion_std::code(value)); }
template <typename S>
IECWString<1> CHAR_TO_WSTRING(const S &value) { return CHAR_TO_WCHAR(value); }
template <typename S>
IECString<1> WCHAR_TO_STRING(const S &value) { return WCHAR_TO_CHAR(value); }
// The first character of a string; 0 (empty) for an empty one.
template <typename S>
IECString<1> STRING_TO_CHAR(const S &value) { return procerion_std::character(procerion_std::code(value)); }
template <typename S>
IECWString<1> WSTRING_TO_WCHAR(const S &value) { return procerion_std::wide_character(procerion_std::code(value)); }

// Table 40: ASSERT. A condition that does not hold is written to the runtime's log, once per
// place in the program; the program runs on.
inline bool procerion_assert(bool holds, const char *condition, const char *file, int line, bool &reported) {
    if (!holds && !reported) {
        reported = true;
        std::fprintf(stderr, "procerion-runtime: ASSERT failed: %s (%s:%d)\n", condition, file, line);
        std::fflush(stderr);
    }
    return holds;
}

// Tables 8–10 and 22: LTIME, LDATE, LTOD and LDT (runtime v0.37.0). scripts/st-rewrite.mjs gives
// the variables and literals the short type, which STruC++ already holds in 64 bits at the long
// type's resolution (TIME, TOD and DT in nanoseconds, DATE in days). The conversions of the long
// types keep their names, so they are here: to and from numbers in nanoseconds (an LDATE as the
// nanoseconds since 1970-01-01 at midnight), and between the long and the short type.
#define PROCERION_LONG_NUMBER(LONG, TO_NS, FROM_NS, NUMBER)                                  \
    template <typename T>                                                                  \
    IEC_##NUMBER LONG##_TO_##NUMBER(const T &value) {                                      \
        return IEC_##NUMBER(static_cast<NUMBER##_t>(TO_NS(value)));                        \
    }                                                                                      \
    template <typename T>                                                                  \
    auto NUMBER##_TO_##LONG(const T &value) {                                              \
        return FROM_NS(static_cast<int64_t>(iec_unwrap(value)));                           \
    }
#define PROCERION_LONG(LONG, TO_NS, FROM_NS)                                                  \
    PROCERION_LONG_NUMBER(LONG, TO_NS, FROM_NS, SINT)                                      \
    PROCERION_LONG_NUMBER(LONG, TO_NS, FROM_NS, INT)                                       \
    PROCERION_LONG_NUMBER(LONG, TO_NS, FROM_NS, DINT)                                      \
    PROCERION_LONG_NUMBER(LONG, TO_NS, FROM_NS, LINT)                                      \
    PROCERION_LONG_NUMBER(LONG, TO_NS, FROM_NS, USINT)                                     \
    PROCERION_LONG_NUMBER(LONG, TO_NS, FROM_NS, UINT)                                      \
    PROCERION_LONG_NUMBER(LONG, TO_NS, FROM_NS, UDINT)                                     \
    PROCERION_LONG_NUMBER(LONG, TO_NS, FROM_NS, ULINT)                                     \
    PROCERION_LONG_NUMBER(LONG, TO_NS, FROM_NS, BYTE)                                      \
    PROCERION_LONG_NUMBER(LONG, TO_NS, FROM_NS, WORD)                                      \
    PROCERION_LONG_NUMBER(LONG, TO_NS, FROM_NS, DWORD)                                     \
    PROCERION_LONG_NUMBER(LONG, TO_NS, FROM_NS, LWORD)                                     \
    PROCERION_LONG_NUMBER(LONG, TO_NS, FROM_NS, REAL)                                      \
    PROCERION_LONG_NUMBER(LONG, TO_NS, FROM_NS, LREAL)
namespace procerion_std {
template <typename T>
int64_t nanoseconds(const T &value) { return static_cast<int64_t>(iec_unwrap(value)); }
template <typename T>
int64_t date_nanoseconds(const T &value) { return DATE_TO_NS(IEC_DATE(static_cast<DATE_t>(iec_unwrap(value)))); }
inline IEC_TIME time_of(int64_t ns) { return IEC_TIME(static_cast<TIME_t>(ns)); }
}  // namespace procerion_std
PROCERION_LONG(LTIME, procerion_std::nanoseconds, procerion_std::time_of)
PROCERION_LONG(LTOD, procerion_std::nanoseconds, TOD_FROM_NS)
PROCERION_LONG(LDT, procerion_std::nanoseconds, DT_FROM_NS)
PROCERION_LONG(LDATE, procerion_std::date_nanoseconds, DATE_FROM_NS)
#undef PROCERION_LONG
#undef PROCERION_LONG_NUMBER
#define PROCERION_SAME(FROM, TO, TYPE)                                                        \
    template <typename T>                                                                  \
    IEC_##TYPE FROM##_TO_##TO(const T &value) {                                            \
        return IEC_##TYPE(static_cast<TYPE##_t>(iec_unwrap(value)));                       \
    }
PROCERION_SAME(TIME, LTIME, TIME)
PROCERION_SAME(LTIME, TIME, TIME)
PROCERION_SAME(TOD, LTOD, TOD)
PROCERION_SAME(LTOD, TOD, TOD)
PROCERION_SAME(DT, LDT, DT)
PROCERION_SAME(LDT, DT, DT)
PROCERION_SAME(DATE, LDATE, DATE)
PROCERION_SAME(LDATE, DATE, DATE)
#undef PROCERION_SAME
template <typename T>
IEC_DATE LDT_TO_LDATE(const T &value) { return DATE_OF_DT(IEC_DT(static_cast<DT_t>(iec_unwrap(value)))); }
template <typename T>
IEC_DATE LDT_TO_DATE(const T &value) { return LDT_TO_LDATE(value); }
template <typename T>
IEC_DATE DT_TO_LDATE(const T &value) { return LDT_TO_LDATE(value); }
template <typename T>
IEC_TOD LDT_TO_LTOD(const T &value) { return TOD_OF_DT(IEC_DT(static_cast<DT_t>(iec_unwrap(value)))); }
template <typename T>
IEC_TOD LDT_TO_TOD(const T &value) { return LDT_TO_LTOD(value); }
template <typename T>
IEC_TOD DT_TO_LTOD(const T &value) { return LDT_TO_LTOD(value); }

// Table 53: the assignment attempt `a ?= b;`, rewritten to `a := PROCERION_ATTEMPT(a, b);` by
// scripts/st-rewrite.mjs (runtime v0.37.0). The result refers to what b refers to when that is
// of a's type (an interface it implements, or the block type or one derived from it), else it is
// NULL. b is an interface or a reference.
namespace procerion_std {
template <typename To, typename From>
To *attempt(From *pointer) {
    if (pointer == nullptr) return nullptr;
    if constexpr (std::is_base_of<To, From>::value) {
        return pointer;
    } else if constexpr (std::is_polymorphic<From>::value) {
        return dynamic_cast<To *>(pointer);
    } else {
        return nullptr;
    }
}
template <typename I>
I *referred(const IEC_INTERFACE<I> &value) { return value.get(); }
template <typename T>
auto referred(const IEC_REF_TO<T> &value) { return value.get(); }
template <typename T>
auto referred(const IECVar<T> &value) { return referred(value.get()); }
}  // namespace procerion_std
template <typename I, typename S>
IEC_INTERFACE<I> PROCERION_ATTEMPT(const IEC_INTERFACE<I> &, const S &source) {
    I *found = procerion_std::attempt<I>(procerion_std::referred(source));
    return found ? IEC_INTERFACE<I>(*found) : IEC_INTERFACE<I>(nullptr);
}
template <typename T, typename S>
IEC_REF_TO<T> PROCERION_ATTEMPT(const IEC_REF_TO<T> &, const S &source) {
    using Target = typename IEC_REF_TO<T>::target_type;
    return IEC_REF_TO<T>(procerion_std::attempt<Target>(procerion_std::referred(source)));
}
template <typename T, typename S>
auto PROCERION_ATTEMPT(const IECVar<T> &target, const S &source) {
    return PROCERION_ATTEMPT(target.get(), source);
}

// Division (runtime v0.39.0). The toolchain's rewrite turns `a / b`, `a MOD b`, DIV(a, b) and
// MOD(a, b) in bodies into these. An integer division by zero is an error in the standard; in
// C++ it is undefined (Windows ends the process, ARM gives any value), so it throws here, and the
// glue stops the program with the outputs off. MOD by zero gives 0, as the standard's MOD does.
// A signed division by -1 is a negation, so the most negative value does not trap on x86.
// REAL / 0 stays a C++ division (infinity or NaN); REAL MOD is fmod.
namespace procerion_std {
template <typename T>
constexpr bool integral() { return std::is_integral<raw<T>>::value && !std::is_same<raw<T>, bool>::value; }
[[noreturn]] inline void division_by_zero() { throw std::domain_error("Integer division by zero"); }
}  // namespace procerion_std
template <typename A, typename B>
auto PROCERION_DIV(const A &a, const B &b) -> decltype(a / b) {
    if constexpr (procerion_std::integral<B>()) {
        if (iec_unwrap(b) == 0) procerion_std::division_by_zero();
        if constexpr (std::is_signed<procerion_std::raw<B>>::value) {
            using Q = procerion_std::raw<decltype(a / b)>;
            if constexpr (std::is_integral<Q>::value) {
                if (iec_unwrap(b) == -1) {
                    using U = typename std::make_unsigned<Q>::type;
                    return decltype(a / b)(static_cast<Q>(U(0) - static_cast<U>(static_cast<Q>(iec_unwrap(a)))));
                }
            }
        }
    }
    return a / b;
}
template <typename A, typename B>
auto PROCERION_MOD(const A &a, const B &b) {
    if constexpr (procerion_std::integral<A>() && procerion_std::integral<B>()) {
        using R = decltype(a % b);
        if (iec_unwrap(b) == 0) return R(0);
        if constexpr (std::is_signed<procerion_std::raw<B>>::value) {
            if (iec_unwrap(b) == -1) return R(0);
        }
        return R(a % b);
    } else {
        using R = typename std::common_type<procerion_std::raw<A>, procerion_std::raw<B>>::type;
        return static_cast<R>(std::fmod(static_cast<double>(iec_unwrap(a)), static_cast<double>(iec_unwrap(b))));
    }
}

// USTRING, the UTF-8 string of the 2025 edition (table 10, runtime v0.41.0). The rewrite makes a
// USTRING a STRING, whose bytes are the UTF-8 the source was written in; LEN counts bytes. These
// convert to and from WSTRING (UTF-16) by character; a byte sequence that is not UTF-8, or a
// lone surrogate, becomes U+FFFD, and a character that does not fit is left out whole.
namespace procerion_std {
template <std::size_t N>
uint32_t utf8_next(const IECString<N> &value, std::size_t &i) {
    const std::size_t length = value.length();
    const auto at = [&](std::size_t k) { return static_cast<uint8_t>(value[k]); };
    const uint8_t first = at(i++);
    if (first < 0x80) return first;
    std::size_t more = 0;
    uint32_t point = 0, least = 0;
    if ((first & 0xE0) == 0xC0) { more = 1; point = first & 0x1F; least = 0x80; }
    else if ((first & 0xF0) == 0xE0) { more = 2; point = first & 0x0F; least = 0x800; }
    else if ((first & 0xF8) == 0xF0) { more = 3; point = first & 0x07; least = 0x10000; }
    else return 0xFFFD;
    for (std::size_t k = 0; k < more; ++k) {
        if (i >= length || (at(i) & 0xC0) != 0x80) return 0xFFFD;
        point = (point << 6) | (at(i++) & 0x3F);
    }
    if (point < least || point > 0x10FFFF || (point >= 0xD800 && point <= 0xDFFF)) return 0xFFFD;
    return point;
}
template <std::size_t N>
IECWString<N> utf16_of(const IECString<N> &value) {
    char16_t units[N + 1];
    std::size_t length = 0, i = 0;
    while (i < value.length()) {
        const uint32_t point = utf8_next(value, i);
        if (point < 0x10000) {
            if (length + 1 > N) break;
            units[length++] = static_cast<char16_t>(point);
        } else {
            if (length + 2 > N) break;
            units[length++] = static_cast<char16_t>(0xD800 + ((point - 0x10000) >> 10));
            units[length++] = static_cast<char16_t>(0xDC00 + ((point - 0x10000) & 0x3FF));
        }
    }
    return IECWString<N>(units, length);
}
template <std::size_t N>
IECString<3 * N> utf8_of(const IECWString<N> &value) {
    char bytes[3 * N + 1];
    std::size_t length = 0, i = 0;
    while (i < value.length()) {
        uint32_t point = static_cast<uint16_t>(value[i++]);
        if (point >= 0xD800 && point <= 0xDBFF && i < value.length() && (static_cast<uint16_t>(value[i]) & 0xFC00) == 0xDC00) {
            point = 0x10000 + ((point - 0xD800) << 10) + (static_cast<uint16_t>(value[i++]) - 0xDC00);
        } else if (point >= 0xD800 && point <= 0xDFFF) {
            point = 0xFFFD;
        }
        const std::size_t size = point < 0x80 ? 1 : point < 0x800 ? 2 : point < 0x10000 ? 3 : 4;
        if (length + size > 3 * N) break;
        if (size == 1) bytes[length++] = static_cast<char>(point);
        else {
            bytes[length++] = static_cast<char>((size == 2 ? 0xC0 : size == 3 ? 0xE0 : 0xF0) | (point >> (6 * (size - 1))));
            for (std::size_t k = size - 1; k > 0; --k) bytes[length++] = static_cast<char>(0x80 | ((point >> (6 * (k - 1))) & 0x3F));
        }
    }
    return IECString<3 * N>(bytes, length);
}
}  // namespace procerion_std

template <typename S>
auto USTRING_TO_WSTRING(const S &value) { return procerion_std::utf16_of(procerion_std::text(value)); }
template <typename S>
auto WSTRING_TO_USTRING(const S &value) { return procerion_std::utf8_of(procerion_std::wide(value)); }
template <typename S>
auto USTRING_TO_STRING(const S &value) {
    using Text = typename std::decay<decltype(procerion_std::text(value))>::type;
    return Text(procerion_std::text(value));
}
template <typename S>
auto STRING_TO_USTRING(const S &value) { return USTRING_TO_STRING(value); }

}  // namespace strucpp

#define ASSERT(condition)                                                                 \
    ([&]() -> bool {                                                                        \
        static bool procerion_reported = false;                                             \
        return ::strucpp::procerion_assert(static_cast<bool>(condition), #condition, __FILE__, \
                                           __LINE__, procerion_reported);                   \
    }())

// The profiler (runtime v0.90.0): with `// procerion:profile` in the source, st-rewrite.mjs puts
// `{external ::procerion_profile::Scope procerion_profile_scope(N);}` first in the body of every
// PROGRAM, FUNCTION_BLOCK, FUNCTION and METHOD, N being its place in profile.json. The guard
// measures each call until the body is left by any way (also RETURN and exceptions): the time
// with the calls it makes (total) and without them (self). The glue publishes, after each run of
// a task, what that run spent in each POU it called (`last`); the runtime reads it all as the
// variables PROCERION_PROFILE.<POU>.* (src/native.rs).
namespace procerion_profile {

constexpr uint32_t MAX_SITES = 1024;

struct Site {
    std::atomic<uint64_t> calls{0};
    std::atomic<uint64_t> total_ns{0};
    std::atomic<uint64_t> self_ns{0};
    std::atomic<uint64_t> max_ns{0};
    std::atomic<uint64_t> last_ns{0};
    std::atomic<uint64_t> last_self_ns{0};
    std::atomic<uint64_t> last_calls{0};
};

inline Site sites[MAX_SITES];

// What the calls on this thread spent since the last run of its task was published.
struct Run {
    uint64_t total_ns[MAX_SITES] = {};
    uint64_t self_ns[MAX_SITES] = {};
    uint32_t calls[MAX_SITES] = {};
    bool touched[MAX_SITES] = {};
    uint32_t list[MAX_SITES] = {};
    uint32_t count = 0;
};

inline Run &run() {
    static thread_local std::unique_ptr<Run> state;
    if (!state) state.reset(new Run());
    return *state;
}

inline bool &running() {
    static thread_local bool seen = false;
    return seen;
}

inline uint64_t now_ns() {
    return static_cast<uint64_t>(std::chrono::duration_cast<std::chrono::nanoseconds>(
                                     std::chrono::steady_clock::now().time_since_epoch())
                                     .count());
}

class Scope;
inline Scope *&current() {
    static thread_local Scope *scope = nullptr;
    return scope;
}

class Scope {
public:
    explicit Scope(uint32_t site)
        : site_(site < MAX_SITES ? site : MAX_SITES - 1), parent_(current()), start_(now_ns()) {
        current() = this;
    }
    Scope(const Scope &) = delete;
    Scope &operator=(const Scope &) = delete;
    ~Scope() {
        const uint64_t elapsed = now_ns() - start_;
        current() = parent_;
        if (parent_) parent_->children_ += elapsed;
        const uint64_t own = elapsed > children_ ? elapsed - children_ : 0;
        Site &site = sites[site_];
        site.calls.fetch_add(1, std::memory_order_relaxed);
        site.total_ns.fetch_add(elapsed, std::memory_order_relaxed);
        site.self_ns.fetch_add(own, std::memory_order_relaxed);
        uint64_t seen = site.max_ns.load(std::memory_order_relaxed);
        while (elapsed > seen &&
               !site.max_ns.compare_exchange_weak(seen, elapsed, std::memory_order_relaxed)) {
        }
        Run &state = run();
        running() = true;
        if (!state.touched[site_]) {
            state.touched[site_] = true;
            state.list[state.count++] = site_;
        }
        state.total_ns[site_] += elapsed;
        state.self_ns[site_] += own;
        state.calls[site_] += 1;
    }

private:
    uint32_t site_;
    Scope *parent_;
    uint64_t start_;
    uint64_t children_ = 0;
};

// After a run of a task, on its thread: what the run spent in each POU it called.
inline void publish() {
    if (!running()) return;
    Run &state = run();
    for (uint32_t i = 0; i < state.count; ++i) {
        const uint32_t site = state.list[i];
        sites[site].last_ns.store(state.total_ns[site], std::memory_order_relaxed);
        sites[site].last_self_ns.store(state.self_ns[site], std::memory_order_relaxed);
        sites[site].last_calls.store(state.calls[site], std::memory_order_relaxed);
        state.total_ns[site] = 0;
        state.self_ns[site] = 0;
        state.calls[site] = 0;
        state.touched[site] = false;
    }
    state.count = 0;
}

inline void reset() {
    for (Site &site : sites) {
        site.calls.store(0, std::memory_order_relaxed);
        site.total_ns.store(0, std::memory_order_relaxed);
        site.self_ns.store(0, std::memory_order_relaxed);
        site.max_ns.store(0, std::memory_order_relaxed);
    }
}

}  // namespace procerion_profile

// The debugger (runtime v0.91.0): with `// procerion:debug` in the source, st-rewrite.mjs puts
// `{external ::procerion_debug::Frame procerion_debug_frame(N);}` first in every PROGRAM,
// FUNCTION_BLOCK, FUNCTION and METHOD (N its place in debug.json) and
// `{external ::procerion_debug::line(L);}` before the first statement of each line L. A task
// that reaches a breakpoint, or the next line of a step, waits in `line` until it is resumed;
// meanwhile the runtime reads and writes the program's variables through the glue, under the
// same lock. Only the task that waits stops; with tasks on threads of their own the others go on.
namespace procerion_debug {

constexpr uint32_t MAX_LINES = 1u << 18;
constexpr uint32_t MAX_FRAMES = 64;

// 0 none, 1 a breakpoint, 2 a breakpoint with a condition or a hit count (runtime v0.92.0).
inline std::atomic<uint8_t> breaks[MAX_LINES];
// Set while a breakpoint is set or a step is under way: without it a probe costs one load.
inline std::atomic<bool> armed{false};
// Set while a step is under way: the probes then look under the lock.
inline std::atomic<bool> stepping{false};

struct Place {
    uint32_t site;
    uint32_t line;
};

struct Stack {
    Place frames[MAX_FRAMES];
    uint32_t depth = 0;  // may pass MAX_FRAMES; only the first MAX_FRAMES are kept
};

inline Stack &stack() {
    static thread_local Stack state;
    return state;
}

inline const char *&task_name() {
    static thread_local const char *name = nullptr;
    return name;
}

enum Mode : uint32_t { CONTINUE = 0, INTO = 1, OVER = 2, OUT = 3, RELEASE = 4 };

struct Shared {
    std::mutex lock;
    std::condition_variable wake;
    bool paused = false;
    uint32_t pauses = 0;
    // The waiting task: where it is.
    std::string task;
    uint32_t line = 0;
    Place frames[MAX_FRAMES];
    uint32_t depth = 0;
    // A step: which thread takes it, from what depth, how.
    bool stepping = false;
    Mode step = CONTINUE;
    uint32_t step_depth = 0;
    std::thread::id stepper;
    uint32_t breakpoints = 0;
    // Asked at a breakpoint with a condition: nonzero = stop. Called on the task's thread with
    // the lock held; it reads the program's variables, nothing of the debugger.
    uint32_t (*filter)(void *, uint32_t) = nullptr;
    void *filter_context = nullptr;
};

inline Shared &shared() {
    static Shared state;
    return state;
}

inline void rearm(Shared &s) {
    stepping.store(s.stepping, std::memory_order_relaxed);
    armed.store(s.stepping || s.breakpoints > 0, std::memory_order_relaxed);
}

inline void wait_here(uint32_t line) {
    Shared &s = shared();
    std::unique_lock<std::mutex> guard(s.lock);
    Stack &own = stack();
    auto marked = [&] { return line < MAX_LINES ? breaks[line].load(std::memory_order_relaxed) : 0; };
    auto stepped = [&] {
        if (!s.stepping || s.stepper != std::this_thread::get_id()) return false;
        return s.step == INTO || (s.step == OVER && own.depth <= s.step_depth) ||
               (s.step == OUT && own.depth < s.step_depth);
    };
    // A condition is asked once per pass, so a hit count counts each pass once.
    uint8_t mark = marked();
    bool hit = mark == 1 || (mark == 2 && s.filter && s.filter(s.filter_context, line) != 0);
    if (!hit && !stepped()) return;
    // Another task waits already: this one waits its turn, then looks again (the breakpoint
    // may be gone by then).
    s.wake.wait(guard, [&] { return !s.paused; });
    if (!(hit && marked() != 0) && !stepped()) return;
    s.stepping = false;
    s.paused = true;
    s.pauses += 1;
    s.task = task_name() ? task_name() : "";
    s.line = line;
    s.depth = own.depth < MAX_FRAMES ? own.depth : MAX_FRAMES;
    for (uint32_t i = 0; i < s.depth; ++i) s.frames[i] = own.frames[i];
    rearm(s);
    s.wake.notify_all();
    s.wake.wait(guard, [&] { return !s.paused; });
    // A step that was asked for starts from here.
    if (s.stepping && s.stepper == std::thread::id()) {
        s.stepper = std::this_thread::get_id();
        s.step_depth = own.depth;
    }
}

inline void line(uint32_t number) {
    Stack &own = stack();
    if (own.depth > 0 && own.depth <= MAX_FRAMES) own.frames[own.depth - 1].line = number;
    // Only a line with a breakpoint, or a step, takes the lock; the other tasks go on.
    if (armed.load(std::memory_order_relaxed) &&
        ((number < MAX_LINES && breaks[number].load(std::memory_order_relaxed) != 0) ||
         stepping.load(std::memory_order_relaxed)))
        wait_here(number);
}

class Frame {
public:
    explicit Frame(uint32_t site) {
        Stack &own = stack();
        if (own.depth < MAX_FRAMES) own.frames[own.depth] = Place{site, 0};
        own.depth += 1;
    }
    Frame(const Frame &) = delete;
    Frame &operator=(const Frame &) = delete;
    ~Frame() { stack().depth -= 1; }
};

// Lets the waiting task go on (`mode`), or with RELEASE also takes every breakpoint away.
inline void resume(uint32_t mode) {
    Shared &s = shared();
    std::lock_guard<std::mutex> guard(s.lock);
    if (mode == RELEASE) {
        for (auto &b : breaks) b.store(0, std::memory_order_relaxed);
        s.breakpoints = 0;
        s.stepping = false;
        s.filter = nullptr;
        s.filter_context = nullptr;
    } else if (mode == INTO || mode == OVER || mode == OUT) {
        if (!s.paused) return;
        s.stepping = true;
        s.step = static_cast<Mode>(mode);
        // The waiting thread takes the step when it wakes (wait_here).
        s.stepper = std::thread::id();
    }
    s.paused = false;
    rearm(s);
    s.wake.notify_all();
}

}  // namespace procerion_debug
