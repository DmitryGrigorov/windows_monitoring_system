# PawnIO modules

`AMDFamily17.bin` (AMD Ryzen) and `IntelMSR.bin` (Intel) — signed PawnIO modules from the official release
[namazso/PawnIO.Modules 0.2.12](https://github.com/namazso/PawnIO.Modules/releases/tag/0.2.12), unmodified.
Sources: [AMDFamily17.p](https://github.com/namazso/PawnIO.Modules/blob/main/AMDFamily17.p),
[IntelMSR.p](https://github.com/namazso/PawnIO.Modules/blob/main/IntelMSR.p).
License: LGPL-2.1-or-later (see `COPYING`). The app only loads them into the PawnIO driver through
`DeviceIoControl`; the driver itself (GPL-2.0 with an IOCTL exception) is installed by the user from
[pawnio.eu](https://pawnio.eu/).
