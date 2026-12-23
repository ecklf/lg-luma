---
"lg-luma": patch
---

Fix disabling a mapper startup script on webOS, where `/run` is a symlink or is not root-owned and the pause failed with "Magic Mapper could not complete the request."
