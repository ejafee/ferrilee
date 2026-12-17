"""Inspect local synthetic output payloads and portable ZIP metadata without executing or extracting them."""

from collections import defaultdict
import hashlib
import io
import json
from pathlib import Path, PurePosixPath
import re
import stat
import xml.etree.ElementTree as ET
import zipfile


METADATA_UTC = {"{http://purl.org/dc/terms/}created","{http://purl.org/dc/terms/}modified",
                "{http://purl.org/dc/elements/1.1/}date",
                "{urn:oasis:names:tc:opendocument:xmlns:meta:1.0}creation-date"}
XML_EXTENSIONS={".svg",".xml",".rels",".opf",".ncx",".kml",".gpx",".xhtml"}
IMAGE_EXTENSIONS={".png",".webp",".jpg",".jpeg",".bmp",".gif",".tiff",".tif",".ico"}
ZIP_EXTENSIONS={".zip",".xlsx",".docx",".pptx",".epub",".hwpx",".odt",".ods",".odp",".kmz"}
SANE_BYTES=24*1024*1024  # built-in synthetic suite only
NOTICE_TIME = re.compile(r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?(?:Z|[+-]\d\d:\d\d)?$")
EPUB_ID= re.compile(r"^urn:uuid:[0-9a-f-]{36}$",re.I)


def hash_bytes(data):
    return hashlib.sha256(data).hexdigest()


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream,"sha256").hexdigest() if hasattr(hashlib,"file_digest") else _hash_stream(stream)


def _hash_stream(stream):
    h=hashlib.sha256()
    for block in iter(lambda: stream.read(1024*1024),b""):
        h.update(block)
    return h.hexdigest()


def inventory_zip(path):
    entries={}
    lowered=set()
    categories=defaultdict(lambda:{"count":0,"logical_bytes":0,"compressed_bytes":0})
    with zipfile.ZipFile(path) as archive:
        for ent in archive.infolist():
            if ent.is_dir():
                continue
            if "\\" in ent.filename:
                raise ValueError(f"ZIP has invalid separator spelling: {ent.filename}")
            name=PurePosixPath(ent.filename)
            if name.is_absolute() or ".." in name.parts or ":" in ent.filename or not name.parts:
                raise ValueError(f"Unsafe portable ZIP entry: {ent.filename}")
            if stat.S_ISLNK(ent.external_attr>>16):
                raise ValueError(f"Portable ZIP contains a symlink: {ent.filename}")
            if any(part.rstrip(". ")!=part or not part for part in name.parts):
                raise ValueError(f"Portable ZIP has Windows-ambiguous path component: {ent.filename}")
            lower=str(name).casefold()
            if lower in lowered:
                raise ValueError(f"Duplicate or case-colliding portable ZIP member: {ent.filename}")
            lowered.add(lower)
            entries[str(name)]={"logical_bytes":ent.file_size,"compressed_bytes":ent.compress_size,"crc":f"{ent.CRC:08x}"}
            if lower.startswith("engines/"):
                bucket="/".join(lower.split("/")[:2])
            elif lower.endswith(".pdb"):
                bucket="symbols (.pdb)"
            elif lower.endswith(".xml"):
                bucket="XML documentation and data"
            elif lower.endswith((".dll",".exe",".msix")):
                bucket="exe/dll/msix"
            else:
                bucket="other"
            part=categories[bucket]
            part["count"]+=1
            part["logical_bytes"]+=ent.file_size
            part["compressed_bytes"]+=ent.compress_size
    return dict(archive=path.name, sha256=digest(path), zip_bytes=path.stat().st_size,
                entry_count=len(entries), logical_bytes=sum(e["logical_bytes"] for e in entries.values()),
                categories=dict(categories),entries=entries)


def xml_signature(data,name):
    root=ET.fromstring(data)
    # Ignore only explicitly volatile document package timestamps and generated EPUB UUIDs.
    # Do not normalize arbitrary authored XML/time fields or the visible document.
    if name in ("docProps/core.xml","meta.xml","Contents/header.xml") or name.endswith(".opf"):
        for tag in root.iter():
            value=(tag.text or "").strip()
            if tag.tag in METADATA_UTC and NOTICE_TIME.fullmatch(value):
                tag.text="QA_TIMESTAMP"
            if name.endswith(".opf") and tag.tag=="{http://purl.org/dc/elements/1.1/}identifier" and EPUB_ID.fullmatch(value):
                tag.text="QA_GENERATED_EPUB_ID"
            if name.endswith(".opf") and tag.tag.rsplit("}",1)[-1]=="meta" and tag.attrib.get("property")=="dcterms:modified" and NOTICE_TIME.fullmatch(value):
                tag.text="QA_TIMESTAMP"
    # Prefixes parsed by ElementTree; harmless attribute order is not a content change.
    return hash_bytes(ET.canonicalize(ET.tostring(root,encoding="unicode"),rewrite_prefixes=True).encode())


def signature(data,name,depth=0):
    ext=Path(name).suffix.lower()
    if data.startswith(b"QA: do not overwrite this seeded filename"):
        return None
    if ext in IMAGE_EXTENSIONS:
        from PIL import Image
        with Image.open(io.BytesIO(data)) as image:
            frames=[]
            loop=image.info.get("loop")
            dpi=image.info.get("dpi")
            orientation=image.getexif().get(274)
            icc=image.info.get("icc_profile")
            for i in range(getattr(image,"n_frames",1)):
                image.seek(i)
                frame=image.convert("RGBA")
                # Invisible RGB is irrelevant to appearance; keep exact alpha for every pixel.
                pixels=bytearray(frame.tobytes())
                for j in range(0,len(pixels),4):
                    if pixels[j+3]==0:
                        pixels[j:j+3]=b"\0\0\0"
                frames.append([list(frame.size), image.info.get("duration"), hash_bytes(pixels)])
            return ["decoded-image",image.format,loop,dpi,orientation,hash_bytes(icc) if icc else None,frames]
    if ext==".pdf":
        import fitz
        with fitz.open(stream=data,filetype="pdf") as doc:
            pages=[]
            for page in doc:
                pix=page.get_pixmap(dpi=96,colorspace=fitz.csRGB,alpha=True)
                links=page.get_links()
                for link in links:
                    link.pop("xref",None)
                    link.pop("id",None)
                pages.append([list(page.rect),page.rotation,page.get_text(),repr(links),hash_bytes(pix.samples)])
            meta=doc.metadata or {}
            for key in ("creationDate","modDate"):
                meta.pop(key,None)
            return ["rendered-pdf",doc.is_encrypted,pages,doc.get_toc(),meta]
    if ext in ZIP_EXTENSIONS:
        if depth>2:
            return None
        with zipfile.ZipFile(io.BytesIO(data)) as archive:
            total=0
            parts = {}
            for entry in archive.infolist():
                path=PurePosixPath(entry.filename)
                if path.is_absolute() or ".." in path.parts or "\\" in entry.filename or entry.filename in parts:
                    raise ValueError(f"invalid output ZIP entry: {entry.filename}")
                if entry.is_dir():
                    # ZIP containers omit redundant directory entries under certain engines; keep them since extraction
                    # behavior and empty directories are user-visible.
                    parts[entry.filename]=["dir"]
                    continue
                total+=entry.file_size
                if total>SANE_BYTES:
                    raise ValueError("synthetic archive larger than the semantic bound")
                raw=archive.read(entry)
                try:
                    meaning=signature(raw,entry.filename,depth+1)
                except (ImportError,ValueError,ET.ParseError,OSError):
                    meaning=None
                parts[entry.filename]=meaning if meaning is not None else ["bytes",hash_bytes(raw)]
        return ["archive",parts]
    if ext in XML_EXTENSIONS:
        return ["xml",xml_signature(data,name)]
    if ext==".json":
        return ["json",json.loads(data.decode("utf-8-sig"))]
    if ext in (".csv",".txt",".md",".vtt",".srt",".html",".rtf",".ps",".eps",".gcode"):
        return ["text",data.decode("utf-8-sig").replace("\r\n","\n")]
    return None


def collect(output):
    parsed={}
    root = output.resolve()
    for path in sorted(output.rglob("*")):
        if path.is_symlink() or not path.resolve().is_relative_to(root):
            raise ValueError("unexpected symlink or output outside case directory")
        if not path.is_file():
            continue
        name=path.relative_to(output).as_posix()
        size=path.stat().st_size
        if not 0<size<=SANE_BYTES:
            raise ValueError(f"invalid smoke-test output size: {name} {size}")
        data=path.read_bytes()
        ext=path.suffix.lower()
        result=dict(size=size,sha256=hash_bytes(data))
        try:
            result["meaning"]=signature(data,name)
        except ModuleNotFoundError as exc:
            result["decoder_unavailable"]=exc.name
        except (ValueError,OSError,ET.ParseError,RuntimeError,zipfile.BadZipFile) as exc:
            result["decoder_error"]=f"{type(exc).__name__}: {exc}"
        if ext==".flac" and not data.startswith(b"fLaC"):
            result["decoder_error"]="bad FLAC signature"
        if ext==".7z" and not data.startswith(b"7z\xbc\xaf'\x1c"):
            result["decoder_error"]="bad 7z signature"
        parsed[name]=result
    return parsed


def payload_diff(baseline,candidate):
    problems=[]
    if baseline.keys()!=candidate.keys():
        problems.append(f"output filenames differ: {list(baseline)} vs {list(candidate)}")
    for name in sorted(baseline.keys() & candidate.keys()):
        a,b=baseline[name],candidate[name]
        if a.get("decoder_error") or b.get("decoder_error"):
            problems.append(f"{name}: decoder problem: baseline={a.get('decoder_error')}, candidate={b.get('decoder_error')}")
        elif a["sha256"]==b["sha256"]:
            continue
        elif a.get("meaning") is not None and a.get("meaning")==b.get("meaning"):
            continue
        else:
            absent=a.get("decoder_unavailable") or b.get("decoder_unavailable")
            problems.append(f"{name}: output content changed"+(f" (independent decoder {absent} not installed)" if absent else ""))
    return problems
