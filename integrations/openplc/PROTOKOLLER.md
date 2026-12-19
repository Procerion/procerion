# OpenPLC: methods and protocols

The Norwegian original is [PROTOKOLLER.nb.md](PROTOKOLLER.nb.md).

- **Studio → adapter**: JSON-RPC 2.0 over stdio ([PLUGIN-API.md](../../docs/PLUGIN-API.md)):
  initialize, connect, status, start/stop, build, deploy, read, subscribe, force.
- **Adapter → runtime**: OpenPLC v4's internal HTTPS/REST API with JWT login for control and
  upload, and its debug socket for reading and forcing variables. The API is an internal
  integration surface upstream, so the adapter pins the version it was tested with.
- Authentication and certificate checks stay in the adapter; tokens are never written to
  project files or logs.
- The upstream debug documentation is wrong about command 0x42; the C source is authoritative.

The local API fixture tests the control subset over loopback HTTP; the rest is tested against a
real runtime.

Sources, checked 28 October 2026:

- [Upstream API](https://github.com/Autonomy-Logic/openplc-runtime/blob/main/docs/API.md)
- [Editor integration](https://github.com/Autonomy-Logic/openplc-runtime/blob/main/docs/EDITOR_INTEGRATION.md)
- [Adapter description](../../docs/OPENPLC.md)

Record the runtime release and commit in every lab report.
