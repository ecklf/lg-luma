---
"lg-luma": patch
---

Remove the Home takeover compositor boot logo and spinner to avoid alternating LG/Luma startup screens and unwanted QuickStart+ logos. Preserve early startup and the optional input policy. Existing takeover installations should rerun the updated package's home.sh enable and reboot to replace the copied filter.
