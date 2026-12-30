# Verify linked Khronos loader entrypoints in this Windows build.
import sys,mmap,struct
with open(sys.argv[1],"rb") as f, mmap.mmap(f.fileno(),0,access=mmap.ACCESS_READ) as data:
    if any(data.find(s)<0 for s in (b"xrNegotiateLoaderRuntimeInterface", b"XR_LOADER_DEBUG", b"XR_RUNTIME_JSON")) or data.find(b"openxr_loader.dll")>=0:
        raise SystemExit("Missing linked loader. Build with --features xr-static-loader.")
    header = struct.unpack_from("<I", data, 60)[0] + 24
    if struct.unpack_from("<H", data, header)[0] != 0x20b:
        raise SystemExit("The release requires Windows x64")
    reserve, commit = struct.unpack_from("<QQ", data, header + 72)
    if reserve < 8 * 1024 * 1024:
        raise SystemExit("Not enough startup stack for saved graphics presets")
print("Built-in OpenXR loader confirmed. Stack reserve and initial commitment:", reserve, commit)
