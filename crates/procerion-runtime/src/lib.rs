//! Procerion runtime, first version (step 3a in docs/PLS-PROSESSER.md).
//!
//! - [`program`]: the interface to a compiled PLC program, and a fake for tests.
//! - [`native`]: programs in shared libraries exporting `abi/procerion_program.h`.
//! - [`toolchain`]: builds such a library from ST with STruC++ and a C++ compiler.
//! - [`image`]: the process image and the exchange with located variables.
//! - [`io`]: I/O adapters; a simulated one for PCs.
//! - [`kbus`]: the K-bus on WAGO PFC controllers.
//! - [`bus_link`]: signal bus groups ↔ program variables.
//! - [`scan`]: the scan loop and its statistics.
//! - [`config`]: the runtime's configuration file.
pub mod bundle;
pub mod bus_link;
pub mod certificate;
pub mod config;
pub mod control;
pub mod deploy;
pub mod drivers;
pub mod extensions;
pub mod fieldbus;
pub mod hmi;
pub mod opcua;
pub mod image;
pub mod io;
pub mod kbus;
pub mod modbus_io;
pub mod native;
pub mod package_bus;
pub mod pi_lock;
pub mod plc_services;
pub mod program;
pub mod remote_io;
pub mod run_switch;
pub mod scan;
pub mod scope;
pub mod blackbox;
pub mod alarm_history;
pub mod recipes;
pub mod datasources;
pub mod debug;
pub mod mqtt_sources;
pub mod services;
pub mod shadow;
pub mod std_calls;
pub mod store;
pub mod profile;
pub mod symbols;
pub mod test_run;
pub mod simulate;
pub mod toolchain;
pub mod modbus_points;
pub mod bacnet;
pub mod eip;
pub mod modbus_rtu;
pub mod modbus_server;
pub mod serial;
pub mod status_page;
pub mod retain;
pub mod update;
pub mod update_trust;
pub mod users;
