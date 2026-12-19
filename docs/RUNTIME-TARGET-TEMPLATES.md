# Runtime targets, templates and CNC operation

Logic Studio designs and deploys the IEC application, target configuration and
operator visualization. The deployed operator panel and controller services own
daily operation. Closing Logic Studio must leave job selection, cycle control and
status available.

## Project templates and target profiles

Choose a runtime package and device model in the template. The profile declares
editor languages and IEC object types. Logic Studio shows these declarations in
the template and under Runtime connection. Project creation checks the selected
ST resources against the profile. Runtime discovery and build/deploy checks
continue to apply independently.

A template can provide a shared main program for offline use and a different
entry program for each controller. The optional fields below belong to a
`[[hardware]]` entry in a template manifest. Source paths are relative to the
template and use the same validation as other template assets.

~~~toml
[[hardware]]
id = "controller"
name = "OpenPLC"
package = "org.procerion.openplc"
model = "openplc-v4"
main = "Main.OpenPLC.st"
approach = "Use OpenPLC for IEC machine logic and a separate CNC service for operator jobs."
limitations = "CNC service connection is planned."
~~~

With no target selected, the CNC template opens the offline preview. With
OpenPLC selected, it creates an IEC request/status example with the CNC service
readiness input initialized to false. The service adapter and machine I/O are
separate integration work. Existing templates can omit the new fields and
continue to use their shared main source.

A future Arduino target must identify the actual board, runtime and toolchain.
Its profile and template should expose supported languages and objects,
available I/O, memory and timing constraints, deployment format and supported
operator interfaces. Only capabilities verified for that combination should be
enabled. Arduino support requires its own target package and build/deploy
adapter.

## OpenPLC deployment and CNC jobs

The OpenPLC build/deploy adapter handles the IEC artifact. The planned CNC
service handles independently deployed operator jobs. The panel sends the
original G-code to disk-backed staging and the shared G-code interpreter
validates it block by block. A staged revision becomes selectable after
validation and remains pinned while active. The stream has no fixed whole-file
size ceiling. Local editor and simulator export limits are separate.

OpenPLC owns IEC machine sequences, permissives and auxiliary requests. The
first integration uses simulated axes and an explicit command/status contract
between the CNC service and OpenPLC. The acceptance run closes Logic Studio,
loads and executes all of Griffin Relief from the panel, observes source line
and XYZ, then changes jobs while the IEC program identity stays the same.

## Future Procerion Runtime

Reuse the same job and operator interfaces. The non-realtime CNC Engine
interprets and plans. Motion Core owns axes and performs deterministic
interpolation through a bounded interface. PLC requests and CNC requests share
axis arbitration. File handling, network services and operator UI stay
outside the realtime cycle. Define behavior for communications loss and
trajectory starvation before connecting drives. Emergency stop and STO remain
independent of application IPC and panel connectivity.
