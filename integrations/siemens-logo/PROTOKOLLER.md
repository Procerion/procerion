# LOGO!: protocol questions and first test

The Norwegian original is [PROTOKOLLER.nb.md](PROTOKOLLER.nb.md).

## Identity and scope

The model is 6ED1 052-1FB00-0BA8, a later lab candidate. Record the hardware revision,
firmware, IP address and existing project before a transport or address map is fixed. There is
no Procerion driver.

Ethernet and the web server are documented in the product entry. They do not give a verified
read contract, authentication or symbol model. S7 communication, Modbus TCP, web-based reading
and other access methods must each be checked against the right manual and firmware; none is a
capability. The WAGO 750-362 Modbus profile is no evidence of LOGO! support.

## Proposed first lab run

1. Confirm the order number and firmware in the engineering tool or the identity view.
2. Document which communication is configured and allowed in the device.
3. Choose one known readable point and document its address, data type and reference value.
4. Write a local protocol fixture before read-only adapter code runs against the lab.
5. Compare the value and test timeouts and interruptions; an unknown value must never be shown
   as a valid zero.
6. Document the test evidence and the limited capabilities in the package.

Writing, start/stop, program download and debugging are separate later tasks. Installing a
future package must not start network traffic. This is a proposed test run, not a performed lab
verification.

Primary source: [Siemens product entry](https://sieportal.siemens.com/en-ww/products-services/detail/6ED10521FB000BA8).
The LOGO! manual and firmware-specific communication documentation must be linked to the lab
profile when the hardware is available.
