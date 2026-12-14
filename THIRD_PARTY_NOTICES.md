# Third party notices

The native authentication core uses the Ruijie hash implementation from
MiniEAP, https://github.com/updateing/minieap, commit
983fd4a5851d4a344fab92666c5cdb83f26b2294. The copied files and upstream license
are in third_party/minieap_hashes. Original copyright and license notices
remain in those files. The project is distributed under GPL-3.0.

Local modifications: computePwd's temporary buffer was increased from 40 to
1024 bytes, with input lengths bounded by the C++ caller; standard MD5 is
provided by Windows CNG. The upstream hash algorithm and its reference data
are otherwise unchanged. The integer-type compatibility header was updated
to use stdint.h on modern MSVC without Unix-only includes.

WinPcap/Npcap are runtime dependencies, loaded from their installed system
locations. Their drivers and binaries are not redistributed by this project.

The application mark in assets/app-icon.svg is original project artwork,
distributed under the project GPL-3.0 license.

The school self-service HTTPS and update signature modules statically link
OpenSSL 3.5.9, https://www.openssl.org/, licensed under Apache License 2.0.
Its license, upstream download URL and pinned SHA-256 checksum are in
third_party/openssl; scripts/build_openssl.py downloads and verifies the source
archive on demand into build/deps and compiles minimal static libraries locally.
No OpenSSL DLLs, provider modules or executables from other installed
applications are used.

The build bootstrap downloads a checksum-pinned portable Strawberry Perl
5.42.3.1 solely as a build tool. It is not part of the distributed application
or installed system-wide; the runtime application does not use Perl.

The optional native installer is built with unmodified Inno Setup 7.1.1 by
Jordan Russell and Martijn Laan, https://jrsoftware.org/. Its license and
compiler provenance are in third_party/inno-setup. The compiler is downloaded
with a pinned checksum and used in portable mode under build/deps; the compiler
IDE and its file associations are not installed system-wide.

The installation edition includes the x64 Microsoft Visual C++ 2022 CRT
redistributable files msvcp140.dll, msvcp140_atomic_wait.dll, vcruntime140.dll
and vcruntime140_1.dll from the Visual Studio Build Tools VC/Redist directory.
These unmodified Microsoft redistributables are installed beside the app,
never in the Windows directory. They are subject to Microsoft's Visual Studio
license and distributable-code terms, not the project's GPL. The build verifies
their Microsoft signatures and records hashes in docs/runtime-manifest.json.
See https://learn.microsoft.com/cpp/windows/redistributing-visual-cpp-files
and https://learn.microsoft.com/visualstudio/releases/2022/redistribution.

## NSH desktop

The Windows desktop links [NSH 0.9.0](https://github.com/longbridge/nsh/tree/24aaed6cad66d4456cbaae5145694dd9c1aafae0)
under Apache-2.0 and [Tokio](https://github.com/tokio-rs/tokio) under MIT.
The resolved Rust dependencies are listed in `src/nsh/Cargo.lock`.

## Kubai Icons

The desktop UI uses line icons from [kubai-icons-static 0.24.0](https://github.com/kubai087/kubai-icons).
Copyright (c) 2026 Kubai087 and the Kubai Icons contributors. The MIT license is
included in [assets/kubai/LICENSE](assets/kubai/LICENSE).
