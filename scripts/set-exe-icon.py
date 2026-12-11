#!/usr/bin/env python3
"""Inserta el icono de Aura en un .exe normal, conservando su contenido.

Los .exe single-file de .NET llevan el bundle empaquetado como overlay al final
del PE. Las APIs BeginUpdateResource/UpdateResource reescriben el PE y descartan
ese overlay, asi que esta herramienta se niega a tocar cualquier binario con
overlay. Los binarios Rust propios no tienen overlay y si se pueden parchear.
"""
from __future__ import annotations

import argparse
import ctypes
import io
import os
import shutil
import struct
import sys
import tempfile
from ctypes import wintypes
from pathlib import Path

from PIL import Image

RT_ICON = 3
RT_GROUP_ICON = 14
LANG_NEUTRAL = 0
IDI_APPLICATION = 32512

k32 = ctypes.WinDLL("kernel32", use_last_error=True)
k32.BeginUpdateResourceW.argtypes = [wintypes.LPCWSTR, wintypes.BOOL]
k32.BeginUpdateResourceW.restype = wintypes.HANDLE
k32.UpdateResourceW.argtypes = [
    wintypes.HANDLE,
    wintypes.LPVOID,
    wintypes.LPVOID,
    wintypes.WORD,
    wintypes.LPVOID,
    wintypes.DWORD,
]
k32.UpdateResourceW.restype = wintypes.BOOL
k32.EndUpdateResourceW.argtypes = [wintypes.HANDLE, wintypes.BOOL]
k32.EndUpdateResourceW.restype = wintypes.BOOL
k32.LoadLibraryExW.argtypes = [wintypes.LPCWSTR, wintypes.HANDLE, wintypes.DWORD]
k32.LoadLibraryExW.restype = wintypes.HMODULE
k32.FindResourceExW.argtypes = [
    wintypes.HMODULE,
    wintypes.LPVOID,
    wintypes.LPVOID,
    wintypes.WORD,
]
k32.FindResourceExW.restype = wintypes.HANDLE
k32.FreeLibrary.argtypes = [wintypes.HMODULE]
k32.FreeLibrary.restype = wintypes.BOOL

shell32 = ctypes.WinDLL("shell32", use_last_error=True)
shell32.ExtractAssociatedIconW.argtypes = [
    wintypes.HINSTANCE,
    wintypes.LPCWSTR,
    ctypes.POINTER(wintypes.WORD),
]
shell32.ExtractAssociatedIconW.restype = wintypes.HICON
user32 = ctypes.WinDLL("user32", use_last_error=True)
user32.DestroyIcon.argtypes = [wintypes.HICON]
user32.DestroyIcon.restype = wintypes.BOOL


def pe_layout(path: Path) -> tuple[int, int, bytes]:
    """Devuelve (tamano, fin de la ultima seccion, overlay)."""
    with path.open("rb") as handle:
        head = handle.read(0x1000)
        handle.seek(0, 2)
        size = handle.tell()
        pe = struct.unpack_from("<I", head, 0x3C)[0]
        if head[pe : pe + 4] != b"PE\0\0":
            raise OSError("no es un PE valido")
        sections = struct.unpack_from("<H", head, pe + 6)[0]
        optional = struct.unpack_from("<H", head, pe + 20)[0]
        table = pe + 24 + optional
        end = 0
        for index in range(sections):
            offset = table + index * 40
            raw_size, raw_ptr = struct.unpack_from("<II", head, offset + 16)
            end = max(end, raw_ptr + raw_size)
        if end > size:
            raise OSError(f"seccion fuera del archivo: {end} > {size}")
        handle.seek(end)
        overlay = handle.read()
    return size, end, overlay


def icon_frames(ico_path: Path) -> list[tuple[int, bytes]]:
    image = Image.open(ico_path)
    sizes = sorted(image.info.get("sizes", []))
    if not sizes:
        raise SystemExit("el .ico no declara tamanos")
    frames: list[tuple[int, bytes]] = []
    for width, height in sizes:
        if width != height:
            continue
        image.size = (width, height)
        buffer = io.BytesIO()
        image.convert("RGBA").save(buffer, format="PNG")
        frames.append((width, buffer.getvalue()))
    return frames


def group_directory(frames: list[tuple[int, bytes]]) -> bytes:
    header = struct.pack("<HHH", 0, 1, len(frames))
    entries = bytearray()
    for index, (size, data) in enumerate(frames, start=1):
        dimension = 0 if size >= 256 else size
        entries += struct.pack(
            "<BBBBHHIH",
            dimension,
            dimension,
            0,
            0,
            1,
            32,
            len(data),
            index,
        )
    return header + bytes(entries)


def verify_icon(exe: Path) -> None:
    module = k32.LoadLibraryExW(str(exe), None, 0x2)
    if not module:
        raise OSError("LoadLibraryEx fallo al verificar")
    try:
        if not k32.FindResourceExW(
            module,
            ctypes.c_void_p(RT_GROUP_ICON),
            ctypes.c_void_p(IDI_APPLICATION),
            LANG_NEUTRAL,
        ):
            raise OSError(
                f"el grupo de iconos no quedo en el archivo: {ctypes.get_last_error()}"
            )
    finally:
        k32.FreeLibrary(module)

    index = wintypes.WORD(0)
    hicon = shell32.ExtractAssociatedIconW(None, str(exe), ctypes.byref(index))
    if not hicon:
        raise OSError("ExtractAssociatedIcon no devolvio icono")
    user32.DestroyIcon(hicon)


def apply_icon(exe: Path, ico: Path) -> None:
    before_size, before_end, overlay = pe_layout(exe)
    if overlay:
        raise OSError(
            f"el ejecutable tiene un overlay de {len(overlay)} bytes "
            f"(fin de secciones {before_end} de {before_size}); "
            "probablemente sea un single-file de .NET y se perderia. No se toca."
        )
    frames = icon_frames(ico)
    if not frames:
        raise SystemExit("no hay fotogramas utilizables en el .ico")

    descriptor, backup_name = tempfile.mkstemp(prefix="aura-icon-", suffix=".bak")
    os.close(descriptor)
    backup = Path(backup_name)
    shutil.copy2(exe, backup)
    handle = None
    try:
        handle = k32.BeginUpdateResourceW(str(exe), False)
        if not handle:
            raise OSError(f"BeginUpdateResource fallo: {ctypes.get_last_error()}")
        for index, (_, data) in enumerate(frames, start=1):
            buffer = ctypes.create_string_buffer(data, len(data))
            if not k32.UpdateResourceW(
                handle,
                ctypes.c_void_p(RT_ICON),
                ctypes.c_void_p(index),
                LANG_NEUTRAL,
                buffer,
                len(data),
            ):
                raise OSError(
                    f"UpdateResource RT_ICON {index} fallo: {ctypes.get_last_error()}"
                )
        directory = group_directory(frames)
        buffer = ctypes.create_string_buffer(directory, len(directory))
        if not k32.UpdateResourceW(
            handle,
            ctypes.c_void_p(RT_GROUP_ICON),
            ctypes.c_void_p(IDI_APPLICATION),
            LANG_NEUTRAL,
            buffer,
            len(directory),
        ):
            raise OSError(
                f"UpdateResource RT_GROUP_ICON fallo: {ctypes.get_last_error()}"
            )
        if not k32.EndUpdateResourceW(handle, False):
            raise OSError(f"EndUpdateResource fallo: {ctypes.get_last_error()}")
        handle = None

        after_size, after_end, after_overlay = pe_layout(exe)
        if after_overlay:
            raise OSError("aparecio un overlay inesperado tras actualizar")
        verify_icon(exe)
        print(
            f"ok {exe} antes={before_size} despues={after_size} "
            f"frames={len(frames)} overlay=0"
        )
    except Exception:
        if handle is not None:
            k32.EndUpdateResourceW(handle, True)
        shutil.copy2(backup, exe)
        raise
    finally:
        backup.unlink(missing_ok=True)


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Inserta un .ico en un .exe normal; rechaza binarios con overlay"
    )
    parser.add_argument("exe", type=Path)
    parser.add_argument("ico", type=Path)
    args = parser.parse_args()
    if not args.exe.is_file() or not args.ico.is_file():
        parser.error("exe o ico no existen")
    try:
        apply_icon(args.exe, args.ico)
    except (OSError, SystemExit) as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
