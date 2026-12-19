## Procerion LifeEdge – Visual System Awareness

### Overview

LifeEdge is a native feature of Procerion Visu designed to provide continuous visual feedback about system health, operational status, and events through a dynamic indicator along the outer edge of the HMI display.

Traditional HMI systems rely heavily on static status indicators, alarms, and numerical values. If an HMI freezes, the operator may continue looking at an apparently healthy process visualization without realizing that the displayed information is no longer being updated.

LifeEdge addresses this problem by introducing a consistent visual language based on movement, color, intensity, and rhythm. It utilizes the operator's peripheral vision to communicate system activity without occupying valuable screen space or unnecessarily interrupting the operator.

### Design philosophy

- **Awareness without distraction.**
- **Information without interruption.**
- **Attention on demand.**
- **Visible absence of system activity.**

Normal operation should be perceptible without demanding attention, while abnormal conditions should actively attract the operator's attention.

### Visual modes

| Mode | Description |
|---|---|
| **Breathe** | A slow, continuous variation in brightness along the display edge, indicating verified system activity. |
| **Runner** | A small illuminated segment travelling along the display edge, indicating that new non-critical information is available. |
| **Rush** | A faster and more prominent moving edge effect, indicating that an event requires operator attention. |
| **Critical Rush** | A high-priority attention indicator associated with critical alarms or system faults. |
| **Degraded Breathe** | A modified breathing effect indicating reduced system functionality, such as loss of redundancy. |
| **Still** | Absence of visible movement, potentially indicating loss of system activity or a frozen HMI. |

### Breathe – Continuous life indication

Breathe provides a calm and unobtrusive indication that the visualization system is operational.

The animation must be driven by verified system activity rather than an independent decorative animation timer.

The underlying health assessment should include:

- HMI rendering progress.
- Communication with the PLC runtime.
- PLC program execution progress.
- Process data freshness and validity.
- Runtime health.
- Redundancy status, where applicable.

Loss of verified activity must prevent the indicator from continuing to display a normal operating state.

Breathe must not resemble a loading indicator or suggest that the operator is waiting for an operation to complete.

### Runner – Non-critical notifications

Runner provides a secondary visual layer that operates alongside Breathe.

Its purpose is to communicate informational events without demanding immediate operator intervention.

Example events:

- Production job completed.
- CNC machining operation completed.
- Batch processing completed.
- Maintenance reminder.
- Calibration completed.
- Redundancy restored.
- Process sequence awaiting routine operator interaction.

Runner should use a distinct color, limited visual intensity, and a relatively slow movement speed.

Repeated notifications should be rate-limited to prevent visual fatigue. Information must remain available in the notification or event history after the animation has ended.

### Rush – Operator attention

Rush is intended to actively attract the operator's attention through a more prominent movement pattern along the display edge.

Example events:

- New process alarm.
- Equipment malfunction.
- Unexpected process deviation.
- Communication failure.
- Runtime failure.
- Critical loss of functionality.

Rush must support alarm prioritization and acknowledgement. Acknowledging an event may reduce the attention-seeking animation, but must not clear or conceal an active alarm condition.

### Layered architecture

LifeEdge should consist of two independent visual layers:

| Layer | Responsibility |
|---|---|
| **Life Layer** | Continuous indication of verified HMI, communication, and runtime activity. |
| **Notification Layer** | Event-driven visual notifications and attention management. |

The Notification Layer must not conceal the absence of verified system activity.

### Functional requirements

- Native integration into Procerion Visu Runtime.
- Mandatory life indication, independent of the visualization project.
- Persistent visibility across process screens and navigation.
- Integration with runtime diagnostics and PLC execution monitoring.
- Integration with alarm and event management.
- Support for redundant PLC configurations.
- Configurable colors, brightness, edge thickness, and animation speed within predefined limits.
- Centralized notification prioritization.
- Support for multiple simultaneous events.
- Prevention of notification flooding.
- Support for fullscreen and multi-monitor installations.
- Minimal CPU and GPU overhead.
- Consistent behavior across supported operating systems and HMI hardware.

### Reliability and safety considerations

LifeEdge must be designed to avoid presenting a false indication of system health.

A running operating system process does not guarantee that the HMI is responsive. Similarly, an active network connection does not guarantee that the PLC program is executing or that process data remains valid.

LifeEdge must therefore derive its normal operating indication from actual system progress and verified data freshness.

A frozen HMI should be visually distinguishable from an operational HMI without requiring operator interaction.

LifeEdge is a system awareness and diagnostic feature. It is not a replacement for independent safety functions, certified alarm systems, or functional safety mechanisms.

### Validation and testing

- HMI process suspension.
- Rendering thread deadlock.
- Frozen process visualization.
- PLC runtime failure.
- IEC program execution stopped.
- Communication interruption.
- Stale and duplicated process data.
- Network latency and packet loss.
- Redundant controller failover.
- Multiple simultaneous notifications.
- Extended operator exposure and visual fatigue.
- Visibility under varying lighting conditions.
- Multi-monitor control room environments.
- Accessibility for operators with color vision deficiencies.

### Development milestones

- [ ] **M1 – Visual engine:** Implement edge rendering, Breathe, Runner, Rush, and Still.
- [ ] **M2 – Life monitoring:** Connect visual activity to verified HMI, communication, and PLC execution progress.
- [ ] **M3 – Notification engine:** Implement event-driven Runner notifications.
- [ ] **M4 – Alarm integration:** Implement Rush, alarm prioritization, and acknowledgement.
- [ ] **M5 – High Availability integration:** Visualize degraded redundancy, failover, and restored redundancy.
- [ ] **M6 – Configuration:** Implement appearance profiles and configuration within Procerion Logic Studio.
- [ ] **M7 – Fault injection and validation:** Verify behavior under application, communication, runtime, and rendering failures.
- [ ] **M8 – Operator validation:** Evaluate peripheral visibility, distraction, accessibility, and long-term usability.

### Long-term objective

Establish LifeEdge as a recognizable and consistent visual language across the Procerion ecosystem, improving operator awareness, confidence, and responsiveness without increasing the complexity of industrial process visualizations.

**Breathe — I am alive.**

**Runner — I have something to tell you.**

**Rush — I need your attention.**

**Still — Do not assume I am alive.**