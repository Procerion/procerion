---
title: Visualizations and HMI
category: studio
keys:
---
A visualization is an operator panel with its own design. A project can have several, for example one in the plant room, one in the reception and one per zone. The same design runs as a native panel, in the browser and on Android.

## Creating and drawing

- Insert → New visualization … creates one. It appears under Visualizations in the project tree with an HMI id that does not change when you rename it.
- Click the visualization to open the Visu Designer. Choose components from the palette, place them on the canvas and set the properties of the selected component.
- Bind components to variables with Browse PLC variables. The list comes from the last build; before building, Studio shows the paths from the declarations.
- Add alarm binds an alarm to a BOOL signal. It is listed while the signal is on.
- Preview runs the panels: with live data when Studio is connected and something is bound to a variable, otherwise with sample data. Tick Live data to show the values from the connected runtime instead: build, upload and connect (Online → Runtime connection …), and the preview reads the bound signals beside the Watch list, without changing it, and first if the runtime cannot read everything at once. Commands write from the preview only when Commands write to the PLC is switched on (see below). A template shows its first instance. A Trend bound to a single variable draws the values recorded since the preview or the HMI connected (the last minute). If Studio is not connected when you tick Live data, it asks whether to connect now, opens the connection settings, or waits.
- A button can write to the PLC under Actions → Write to PLC: Set (TRUE), Reset (FALSE), Toggle, Momentary (TRUE while held) or Write value, optionally with a confirmation. The HMI gateway makes the write only when it runs with --allow-writes (which needs an access token), only for what the design declares, and logs each command. In the preview, commands write only with Live data and Commands write to the PLC switched on, once through Studio’s runtime connection, and each write is logged in the project’s audit log (.studio/audit/writes.jsonl).
- A Numeric component can let the operator set its variable (Bindings → Operator input), optionally within a minimum and maximum. In the HMI a pencil marks it; clicking the value asks for a new one, and the gateway writes it only as a number within the limits.
- A Numeric component can show a unit after the value (Bindings → Unit) and colour it against limits (Bindings → Limits): beyond a warning limit yellow, beyond an alarm limit red.
- Operator input can show a numeric keypad for touch panels, be a password or PIN (typed as ●●●●, never shown, published or logged) and allow only certain characters, such as 0123456789. A PIN is written to an integer variable that the program checks; leading zeros are lost. The Unit field has a list of common units such as °C.
- Each design chooses how numbers are shown, 17.9 or 17,9 (Decimal sign in the Visu tab); operators may type either a point or a comma, and the keypad shows the design’s separator.
- Operator input can offer named choices (Bindings → Operator input → Choices), such as Auto = 0, Manual = 1, Off = 2: the component shows the name of the current value, a click shows a button per choice, and only their values are written.
- Any component can be shown only while a signal is on (Bindings → Visibility → Visible when, a BOOL), for example an alarm symbol; in the editor and with sample data it is always shown. Gauge, Bar, Progress and Tank take limits like Numeric: the fill turns yellow at a warning and red at an alarm.
- A valve bound to a number 0–100 shows its position as a bar and a percentage. A pipe with Full flow at (Bindings) moves faster or slower with the value, at full speed at that value.
- A pipe can bend (Bindings → Course → Make a bend): drag its points on the canvas or set them in the list; the flow runs along the whole course, from the first point to the last when the value is positive.
- Drag an end of the pipe onto a pump, valve, tank, fan, damper, motor or another pipe and it attaches to the middle of a side or to the pipe's point (a T-join). The pipe grows or moves so the whole course fits, also when a point is dragged outside the old frame.
- "Ventilation duct" draws the pipe as a wider duct with square ends and corners.
- An attached pipe follows: move or resize the pump, valve, tank, fan, damper or motor and the pipe ends on it move along (one undo step); move a whole pipe and pipes T-joined to its points follow. Pull an end away to detach it.
- A pipe without a binding takes its flow from the pump or fan it is attached to: running, the flow runs away from it, also into pipes T-joined further on. "Reverse the flow direction" turns a pipe's direction round.
- Pipes that cross without a joint are drawn with a bridge: the pipe further up in Layers leaves a gap in the one below. Ends that meet are a joint, not a crossing.
- Operator input with Min and Max can show a slider (Bindings → Operator input → Slider, with an optional step) beside the text field.
- Every component can have its own look under Properties → Style: background, border colour and width, corner radius and text colour, and for buttons a button background and text. An unticked colour uses the theme.
- Pipes and Energy flow show the direction of flow from the sign of the bound value (a number with or without unit, or on/off). In the editor an arrow marks it; in the preview, with live data and in the HMI the flow moves. In Energy flow, PV, battery and grid feed the hub when positive, and the load draws from it.
- A running fan turns its blades, a running pump or motor shows a turning ring of dots, and alarm lamps in a status list blink, in the preview, with live data and in the HMI.
- Energy flow can bind each branch separately (Bindings → Bind each branch separately): one variable and unit each for PV, battery, grid and load.
- A status list can bind one signal per lamp (Bindings → Lamps), typically a BOOL, with the colour it shows when on: green, yellow or red. A status word such as Fault or Trip sets the colour itself.

## Templates for several zones

- Write `{parameter}` in signal paths, titles or row texts, for example `MAININSTANCE.{zone}.TEMP`. The visualization then becomes a template.
- Instances … adds one instance per zone. Each instance becomes its own HMI with its own values and HMI id.

## Running against the PLC

- Build the program and choose Export symbol table … in Watch. Export again after every change to the program.
- Start procerion-hmi-gateway with --project (the project file), --symbols (the symbol table) and --endpoint (the runtime's address). The gateway reads the runtime and owns the alarm state for all panels.
- Connect the panel to the gateway with the address and the HMI id, for example `procerion-visu ws://plc:8790/sone-2`.
- The HMI gateway on a Procerion PLC (runtime v0.72.0 or newer, TLS on the control port) is encrypted with the runtime's certificate: browsers open `https://plc:8790/sone-2`, and a native panel uses `procerion-visu wss://plc:8790/sone-2 --ca ca.pem` with the runtime's CA certificate. A renewal in the Certificates card reaches the next connection.

## Alarm configuration

Add object → Alarm configuration … under a PLC gives the PLC's alarms. They are evaluated in the PLC program, not in the HMI: Studio writes them into the program at build, after its declarations and on the same line (the program's line numbers stay), and they run at the start of each scan. They run in the first program a task calls, or the one chosen under Program.

- Each alarm has a name, a message, a severity (High, Medium, Low, Info), a condition and an on delay. The condition is a BOOL that is TRUE or FALSE, a value above or below a limit (a number or a variable) with hysteresis, or an ST expression in the program's scope, such as Level > 80 AND Pump.Run.
- The program gets Alarm_<Name>_Active, Alarm_<Name>_Unacked, Alarm_<Name>_Ack and Alarm_<Name>_Count. Write TRUE to _Ack to acknowledge; the program sets it back. An alarm without Acknowledge ticked is never unacknowledged.
- Alarms_Active and Alarms_Unacked count them, Alarms_Highest gives the highest severity of the active ones (4 high … 1 info, 0 none), and Alarms_AckAll acknowledges every alarm.
- Online reads their state from the PLC; Acknowledge and Acknowledge all write from Studio, in the audit log.
- On an HMI: select an alarm list and tick Alarms from the PLC's alarm configuration under Alarms. The list then shows every alarm of the configuration, kept in step with it, beside its own rows. The PLC owns their state: the list shows what the program says (active, acknowledged, gone but not acknowledged), and Acknowledge writes TRUE to each alarm's _Ack. That needs writes on the HMI gateway (HMI on the PLC: Writes; on a PC: --allow-writes); a read-only gateway leaves them unacknowledged, and the panel gets a message saying why (also when the PLC is not reached or refuses the write). In the Visu preview, switch on Commands write to the PLC with live data.
- Messages per language: add languages with + Language in the alarm configuration and write the message in each column. An HMI shows the message of its own language, else the message itself: the web page the browser's language (or ?lang=de in the address), procerion-visu --language de (or PROCERION_LANGUAGE), the Visu preview Studio's language. Export texts… and Import texts… move the messages as CSV (Name;Message;de;fr …) to and from a translator.
- Alarm history on the PLC: the Procerion runtime (v0.43.0 or newer) keeps what happened to the alarms of the alarm configuration (raised, cleared, acknowledged) in a file on the PLC, also when no one is connected; the last 1000 events are kept. History on the PLC in the alarm configuration shows it newest first, with a filter and Export CSV…. An alarm that comes and goes very often gives at most 120 events a minute; the rest are counted in one «Left out» event.
- Erasing and exporting: Export CSV… in History on the PLC saves everything the PLC keeps (it waits until all of it is read). Erase on the PLC… deletes the history there after a confirmation (Procerion runtime v0.44.0 or newer); one event says who erased it and when, and the alarms on now stay in it. The HMI gateway cannot erase.
- Marks in the recordings: with Procerion runtime v0.45.0 or newer the runtime marks the alarms of the alarm configuration in Scope and the black box itself, and an alarm that comes saves the black box when «Save when an alarm comes» is chosen, also without an HMI. The gateway and the preview then mark only the HMI's own alarms. See [[SCOPE]].
- History in the HMI: an alarm list with the PLC's alarms gets a History button next to Acknowledge on the web page and in procerion-visu (through procerion-hmi-gateway 0.999.199 or newer). It shows the history of the list's own alarms, newest first, with date and time in the panel's time, and new events arrive by themselves; press History again for the current alarms. The message is shown in the panel's language. The Visu preview in Studio has the same button with Live data on, when the connected runtime keeps a history.

## Operator login

Tick Operators log in to write under Operator login in the ribbon's Visu tab (the lock) to let only logged-in operators write and acknowledge on the panels. They log in with Log in on the panel (web page and procerion-visu) as a user of the runtime (Users and roles) and get that user's role.

- The role chosen there applies to every write; a button, value or row of a parameter list may name its own under Role, for example engineer for a reset.
- Log out after: the operator is logged out after this long without a write or an acknowledgement (0: until Log out).
- The gateway checks every write and logs who did it in the journal; five wrong logins make the panel wait 30 s.
- Who sees each page: a page may be for a role, for example a service page for engineers. The gateway sends its values only to panels logged in with that role or more, and the panel shows a lock instead of the page until then.
- Operators may log in with a PIN: the panel offers a keypad. An administrator gives each user a PIN of 4 to 8 digits under Users and roles (runtime v0.76.0 or newer); no two users have the same one.
- A touch on the panel keeps the login alive, so an operator who only looks is not logged out.
- In the preview, Preview as shows the pages and lets through the writes a login with that role would get.
- Needs procerion-hmi-gateway 0.999.273 and, on the PLC, Procerion Runtime v0.75.0 or newer. Page roles, PIN codes and activity need 0.999.274 and v0.76.0. The access token is still needed.

## OPC UA on the PLC

Other systems (SCADA, building management, UaExpert) can read the PLC program over OPC UA. Tick Run the OPC UA server on the PLC in the card OPC UA on the PLC under Runtime connection and upload; the Procerion runtime (v0.73.0 or newer, TLS on the control port) starts the server beside itself.

- Clients connect to `opc.tcp://plc:4840` with Basic256Sha256 (sign and encrypt). The program's variables are under the folder PLC, one folder per part of the path.
- A new client is refused until an administrator trusts its certificate in the Certificates card, where it is listed among the refused.
- Clients log in with the user name and password of a runtime user (Users and roles) and get that user's role. Writing needs Clients may write to the program, the role operator or above, and a variable the symbol configuration lets them write (all of them without a symbol configuration). The runtime logs every write.
- Clients without a user name may read only when that is ticked. The endpoint without encryption is only for a closed network: the server takes only anonymous readers there.

## The life edge

The edge around the HMI shows that the PLC program is actually running. It breathes green as long as the runtime reports new scans through the gateway. When it stands still and grey, do not trust the values. That happens when the program is stopped, the connection is broken, the gateway has frozen or the runtime is gone. The reason is shown in procerion-visu's status line and as a tooltip on the edge in the browser. Needs gateway 0.999.248 and Procerion Runtime v0.64.0 or later. With reduced motion (the browser setting, or `PROCERION_REDUCED_MOTION=1` for procerion-visu) the edge is steady green instead of breathing.

## Notes

- **Symbol Configuration** (Add object → Symbol configuration … under a Procerion PLC) limits what the HMI gateway on the PLC may read and write: only the listed variables, and writing only for those marked «Read and write». Studio itself is not limited. MQTT publishing must also be within it (Studio 0.999.278, runtime v0.77.0). «Add the HMI's signals» lists what the HMI on the PLC uses; the build stops if a signal is missing. Procerion runtime v0.42.0 or newer. Access paths the program declares with `VAR_ACCESS` are added at every build (`READ_WRITE` gives writing).
- Export design JSON… and Export Web preview… are in the designer's File menu.
- See also [[WATCH]] and [[GETTING_STARTED]].
