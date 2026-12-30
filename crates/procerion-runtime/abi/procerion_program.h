/*
 * Procerion program interface, ABI version 1.
 *
 * A compiled PLC program is a shared library (.so on Linux, .dll on Windows) that exports
 * these C functions. The Procerion runtime loads it and drives it from its scan loop. Any
 * compiler can target this interface: today STruC++ through strucpp_glue.cpp, later
 * Procerion's own ST compiler.
 *
 * Rules for the runtime:
 *   - Every function is called from the scan thread only, never concurrently.
 *   - Located pointers stay valid until the library is unloaded. The runtime copies inputs
 *     to them before running a task and copies outputs from them after.
 *   - Variables are addressed by (array, element) as listed in the program's variable table
 *     (debug-map.json for STruC++).
 *
 * SPDX-License-Identifier: MIT OR Apache-2.0
 */
#ifndef PROCERION_PROGRAM_H
#define PROCERION_PROGRAM_H

#include <stdint.h>

#ifdef _WIN32
#define PROCERION_EXPORT __declspec(dllexport)
#else
#define PROCERION_EXPORT __attribute__((visibility("default")))
#endif

#ifdef __cplusplus
extern "C" {
#endif

#define PROCERION_PROGRAM_ABI 1

/* Located areas and sizes, as in IEC addresses (%IX0.0, %QW10, %MD4). */
#define PROCERION_AREA_INPUT 0
#define PROCERION_AREA_OUTPUT 1
#define PROCERION_AREA_MEMORY 2
#define PROCERION_SIZE_BIT 0
#define PROCERION_SIZE_BYTE 1
#define PROCERION_SIZE_WORD 2
#define PROCERION_SIZE_DWORD 3
#define PROCERION_SIZE_LWORD 4

/* Status codes. */
#define PROCERION_OK 0
#define PROCERION_OUT_OF_RANGE 1
#define PROCERION_READ_ONLY 2
#define PROCERION_BAD_VALUE 3

typedef struct procerion_located {
    uint8_t area;       /* PROCERION_AREA_* */
    uint8_t size;       /* PROCERION_SIZE_* */
    uint16_t byte_index;
    uint8_t bit_index;  /* 0-7, for PROCERION_SIZE_BIT */
    uint8_t reserved[3];
    void *pointer;      /* The variable's storage: one byte (0/1) for a bit. */
} procerion_located;

/* Must return PROCERION_PROGRAM_ABI. */
PROCERION_EXPORT uint32_t procerion_program_abi(void);

/* Identity of the compiled program (for STruC++: the build's MD5). NUL-terminated. */
PROCERION_EXPORT const char *procerion_program_identity(void);

/* Tasks: name and interval in nanoseconds (0 = runs every scan). */
PROCERION_EXPORT uint32_t procerion_task_count(void);
PROCERION_EXPORT uint32_t procerion_task_info(uint32_t task, const char **name,
                                              int64_t *interval_ns);
/* Runs every program instance of a task once. */
PROCERION_EXPORT void procerion_task_run(uint32_t task);

/*
 * Optional (runtime v0.18.0); the runtime looks them up and does without when missing.
 *
 * procerion_threaded: 1 when the library may run different tasks on different threads at
 * the same time (STruC++: built with STRUCPP_THREADED, a lock per global). Then the rule
 * "from the scan thread only" holds per task, and reads and writes of variables may come
 * while tasks run.
 * procerion_task_priority: the task's PRIORITY (0 is the most urgent, as in IEC 61131-3).
 * procerion_task_run_at: as procerion_task_run, with TIME() in the task set to time_ns (the
 * time the task was released at, since the program started).
 * procerion_task_located: the located variables [offset, offset + count) of the task's
 * program number `program`; PROCERION_OUT_OF_RANGE after the last program. Located
 * variables no program claims are global and belong to every task.
 */
PROCERION_EXPORT uint32_t procerion_threaded(void);
PROCERION_EXPORT int32_t procerion_task_priority(uint32_t task);
PROCERION_EXPORT void procerion_task_run_at(uint32_t task, int64_t time_ns);
PROCERION_EXPORT uint32_t procerion_task_located(uint32_t task, uint32_t program,
                                                 uint32_t *offset, uint32_t *count);

/*
 * Optional (runtime v0.19.0): the name of the task that exchanges the I/O and the buses (the
 * bus cycle task). The toolchain adds it when the source has a line
 * "// procerion:bus_task NAME"; without it the runtime takes the shortest interval.
 */
PROCERION_EXPORT const char *procerion_bus_task(void);

/*
 * Optional (runtime v0.20.0): the event tasks, "TASK=VARIABLE;" for each task declared with
 * SINGLE := VARIABLE (a BOOL; a rising edge starts the task). The toolchain adds it from the
 * CONFIGURATION, since STruC++ accepts SINGLE but does not use it. A task without INTERVAL
 * and without SINGLE is freewheeling.
 */
PROCERION_EXPORT const char *procerion_event_tasks(void);

/*
 * Optional (runtime v0.32.0): how many task threads run the program. With more than one, the
 * sync library's LOCK and ACQUIRE may wait for another task; with 1 or 0 (stopping) they never
 * wait, and waits under way end within 20 ms. A program never told waits for nothing.
 */
PROCERION_EXPORT void procerion_sync_threads(uint32_t threads);

/*
 * Optional (runtime v0.38.0): the first fault in the program's code since the last call, for
 * example an array index out of its bounds or a call through a NULL interface. The task
 * functions catch the C++ exception, end the task there and keep the message; the runtime then
 * stops the program with the outputs off. Copies at most size - 1 bytes and a NUL into out and
 * returns 1, or returns 0 when there was none.
 */
PROCERION_EXPORT uint32_t procerion_take_fault(char *out, uint32_t size);

/*
 * Optional (runtime v0.96.0), for a simulation: from now on UTC_SECONDS() gives utc plus the
 * time the running task was released at, not the computer's clock.
 */
PROCERION_EXPORT void procerion_simulate_utc(int64_t utc);

/* Located variables. */
PROCERION_EXPORT uint32_t procerion_located_count(void);
PROCERION_EXPORT uint32_t procerion_located_info(uint32_t index, procerion_located *out);

/* Reads a variable into dest (at most capacity bytes). Returns the number of bytes, or 0. */
PROCERION_EXPORT uint32_t procerion_variable_read(uint8_t array, uint16_t element,
                                                  uint8_t *dest, uint32_t capacity);
/* Writes a variable. The next scan may overwrite it. Returns a status code. */
PROCERION_EXPORT uint32_t procerion_variable_write(uint8_t array, uint16_t element,
                                                   const uint8_t *bytes, uint32_t length);

#ifdef __cplusplus
}
#endif

#endif /* PROCERION_PROGRAM_H */
