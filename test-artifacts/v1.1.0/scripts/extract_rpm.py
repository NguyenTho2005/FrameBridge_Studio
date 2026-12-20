#!/usr/bin/env python3
"""Extract an RPM payload into a directory, validating metadata presence."""
import ctypes as C
import ctypes.util
import pathlib
import sys

rpm, dest = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
lib = C.CDLL(ctypes.util.find_library("archive"))
lib.archive_read_new.restype = C.c_void_p
for name in (
    "archive_read_support_filter_all",
    "archive_read_support_format_all",
    "archive_read_free",
):
    getattr(lib, name).argtypes = [C.c_void_p]
lib.archive_read_open_filename.argtypes = [C.c_void_p, C.c_char_p, C.c_size_t]
lib.archive_read_next_header.argtypes = [C.c_void_p, C.POINTER(C.c_void_p)]
lib.archive_entry_pathname.argtypes = [C.c_void_p]
lib.archive_entry_pathname.restype = C.c_char_p
lib.archive_entry_filetype.argtypes = [C.c_void_p]
lib.archive_entry_filetype.restype = C.c_uint
lib.archive_entry_perm.argtypes = [C.c_void_p]
lib.archive_entry_perm.restype = C.c_uint
lib.archive_read_data.argtypes = [C.c_void_p, C.c_void_p, C.c_size_t]
lib.archive_read_data.restype = C.c_ssize_t
lib.archive_read_data_skip.argtypes = [C.c_void_p]

reader = lib.archive_read_new()
lib.archive_read_support_filter_all(reader)
lib.archive_read_support_format_all(reader)
assert lib.archive_read_open_filename(reader, str(rpm).encode(), 65536) == 0
buffer = C.create_string_buffer(65536)
count = 0
try:
    while True:
        entry = C.c_void_p()
        result = lib.archive_read_next_header(reader, C.byref(entry))
        if result == 1:
            break
        assert result == 0, result
        raw_path = lib.archive_entry_pathname(entry).decode()
        rel = raw_path.lstrip("./")
        if not rel or rel.startswith("/"):
            continue
        target = (dest / rel).resolve()
        if not str(target).startswith(str(dest.resolve()) + "/"):
            raise RuntimeError(f"Unsafe RPM path: {raw_path}")
        filetype = lib.archive_entry_filetype(entry)
        mode = lib.archive_entry_perm(entry)
        if filetype == 0o040000:  # directory
            target.mkdir(parents=True, exist_ok=True)
        elif filetype == 0o120000:  # symlink
            # libarchive data is the link target
            target.parent.mkdir(parents=True, exist_ok=True)
            chunks = []
            while n := lib.archive_read_data(reader, buffer, len(buffer)):
                assert n > 0
                chunks.append(buffer.raw[:n])
            target.symlink_to(b"".join(chunks).decode())
        else:
            target.parent.mkdir(parents=True, exist_ok=True)
            with target.open("wb") as out:
                while n := lib.archive_read_data(reader, buffer, len(buffer)):
                    assert n > 0
                    out.write(buffer.raw[:n])
            target.chmod(mode & 0o777)
        count += 1
finally:
    lib.archive_read_free(reader)
print(f"extracted {count} entries to {dest}")
