---
"lg-luma": patch
---

Support LG's secure local remote-control interface on port 3001, with port 3000 fallback for older TVs. Send an explicit native-client origin on control and pointer connections to address invalid-origin rejection. Keep pointer input on the selected loopback transport, respect pairing refusal and expose bounded, credential-redacted failure diagnostics, including TV-provided WebSocket close codes and reasons, in the paired page's information dialog. Rename the switches to Remote Access and Full Control without changing stored preferences.
