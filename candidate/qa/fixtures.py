"""Small, locally generated fixtures for a Filee v2.6.0 vs. candidate comparison."""

import base64
import json
import math
from pathlib import Path
import struct
import wave
import zipfile
import zlib


def png(path: Path, width: int, height: int, variant=0):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    rows = bytearray()
    for y in range(height):
        rows.append(0)
        for x in range(width):
            rows.extend(((x*7+y*3+variant)%256, (x*2+y*11)%256, (x*3+y*5)%256, (200+x+y)%256))
    path.write_bytes(b"\x89PNG\r\n\x1a\n"
                     + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0))
                     + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


def pdf(path: Path, *pages):
    """Write non-encrypted PDF with a simple text stream and distinct page boxes."""
    objects = [b"<< /Type /Catalog /Pages 2 0 R >>",
               f"<< /Type /Pages /Count {len(pages)} /Kids [{' '.join(f'{4+2*i} 0 R' for i in range(len(pages)))}] >>".encode(),
               b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"]
    for i, (label, w, h) in enumerate(pages):
        page = f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Resources << /Font << /F1 3 0 R >> >> /Contents {5+2*i} 0 R >>"
        stream = f"BT /F1 18 Tf 30 60 Td ({label}) Tj ET".encode()
        objects.extend([page.encode(), f"<< /Length {len(stream)} >>\nstream\n".encode() + stream + b"\nendstream"])
    data = bytearray(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n")
    offsets = [0]
    for i, obj in enumerate(objects, 1):
        offsets.append(len(data))
        data.extend(f"{i} 0 obj\n".encode() + obj + b"\nendobj\n")
    xref = len(data)
    data.extend(f"xref\n0 {len(offsets)}\n0000000000 65535 f \n".encode())
    for offset in offsets[1:]:
        data.extend(f"{offset:010} 00000 n \n".encode())
    data.extend(f"trailer\n<< /Size {len(offsets)} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode())
    path.write_bytes(data)


def zip_parts(path: Path, members):
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED) as z:
        for name, data in members.items():
            item = zipfile.ZipInfo(name, (2020, 1, 1, 0, 0, 0))
            item.compress_type = zipfile.ZIP_DEFLATED
            z.writestr(item, data)


def docx(path: Path):
    zip_parts(path, {
        "[Content_Types].xml": '<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>',
        "_rels/.rels": '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>',
        "word/document.xml": '<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Field notes 42. Alpha and beta.</w:t></w:r></w:p><w:sectPr><w:pgSz w:w="12240" w:h="15840"/></w:sectPr></w:body></w:document>',
    })


def make_fixtures(folder: Path):
    folder.mkdir()
    for name in ("empty", "batch", "batch/nested", "pdf-order", "bench-images"):
        (folder / name).mkdir()
    png(folder / "photo.png", 57, 37)
    (folder / "broken.png").write_bytes((folder / "photo.png").read_bytes()[:41])
    for i, name in enumerate(["photo 2 (図).PNG", "--literal.png", "batch/image10.png", "batch/nested/image2.png"]):
        png(folder / name, 31, 29, i+1)
    # Deterministic RGBA batch ensures the same source busyness on both builds.
    for i in range(3):
        png(folder / "bench-images" / f"image-{i+1}.png", 640, 480, i*37)
    pdf(folder / "pages.pdf", ("FIRST_FIXTURE_PAGE", 300, 240), ("SECOND_FIXTURE_PAGE", 320, 280))
    pdf(folder / "pdf-order" / "report 10.pdf", ("TEN_FIXTURE_PAGE", 301, 241))
    pdf(folder / "pdf-order" / "report 2.pdf", ("TWO_FIXTURE_PAGE", 302, 242))
    docx(folder / "report.docx")
    zip_parts(folder / "bundle.zip", {
        "alpha.txt": b"archived sample text\n",
        "subfolder/beta.bin": bytes(range(64)),
        "subfolder/日本語.txt": "tiny Unicode ZIP fixture\n",
    })
    samples = {
        "sheet.csv": 'Name,Units,Price\na,3,14.50\n"b,b",7,22.25\n',
        "note.md": "# Field notes\n\nA **bold** example with 42.\n\n- one\n- two\n",
        "note.rst": "Field notes\n===========\n\nThis is **important**.\n",
        "note.rtf": r"{\rtf1\ansi\deff0{\fonttbl{\f0 Liberation Serif;}}\fs32 Field notes 42\par}",
        "shape.svg": '<svg xmlns="http://www.w3.org/2000/svg" width="64" height="40" viewBox="0 0 64 40"><rect width="64" height="40" fill="#247897"/><circle cx="22" cy="17" r="10" fill="#ffe891"/></svg>',
        "plot.eps": "%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 64 40\n0 0 1 setrgbcolor\nnewpath 0 0 moveto 30 10 lineto 20 30 lineto closepath fill\nshowpage\n",
        "cue.srt": "1\n00:00:00,120 --> 00:00:01,750\nHello from QA\n\n2\n00:00:02,200 --> 00:00:03,900\nUnicode: 日本語\n",
        "contact.vcf": "BEGIN:VCARD\nVERSION:3.0\nFN:QA Example\nN:Example;QA;;;\nEMAIL:qa@example.invalid\nEND:VCARD\n",
        "calendar.ics": "BEGIN:VCALENDAR\nVERSION:2.0\nPRODID:-//QA Fixture//EN\nBEGIN:VEVENT\nUID:qa-1@example.invalid\nDTSTAMP:20200101T000000Z\nDTSTART:20270209T100000Z\nDTEND:20270209T103000Z\nSUMMARY:Fixture review\nEND:VEVENT\nEND:VCALENDAR\n",
        "table.json": '[{"label":"a","count":3},{"label":"b","count":11}]\n',
        "values.yaml": "title: Filee QA\na: [1, 2, 3]\nb:\n  ready: true\n",
        "board.canvas": json.dumps({"nodes":[{"id":"one","type":"text","text":"# QA Board","x":0,"y":0,"width":210,"height":110},
                                             {"id":"two","type":"text","text":"Second card.","x":270,"y":50,"width":170,"height":100}],
                                    "edges":[{"id":"link","fromNode":"one","fromSide":"right","toNode":"two","toSide":"left"}]}),
        "features.geojson": json.dumps({"type":"FeatureCollection","features":[{"type":"Feature",
            "geometry":{"type":"Point","coordinates":[5.9,42.1]},"properties":{"name":"QA point","size":12}}]}),
        "triangle.obj": "o triangle\nv 0 0 0\nv 1 0 0\nv 1 1 0\nf 1 2 3\n",
        "sample.gcode": "; harmless preview only\nG90\nG21\nG0 X0 Y0 Z0.2\nG1 X20 Y0 E1\nG1 X20 Y20 E2\nG1 X0 Y0 E3\n",
        "letter.eml": 'From: qa@example.invalid\r\nTo: recipient@example.invalid\r\nSubject: Offline QA\r\nDate: Mon, 02 Jan 2023 09:00:00 +0000\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary="qa-fixture"\r\n\r\n--qa-fixture\r\nContent-Type: text/plain; charset=UTF-8\r\n\r\nRead this minimal email.\r\n--qa-fixture\r\nContent-Type: text/plain\r\nContent-Disposition: attachment; filename="note.txt"\r\nContent-Transfer-Encoding: base64\r\n\r\n'+base64.b64encode(b'QA attachment.\n').decode()+'\r\n--qa-fixture--\r\n',
    }
    for name, content in samples.items():
        (folder / name).write_bytes(content.encode("utf-8"))
    with wave.open(str(folder / "sample.wav"), "wb") as f:
        f.setparams((1, 2, 16000, 0, "NONE", "not compressed"))
        f.writeframes(b"".join(struct.pack("<h", round(5000 * math.sin(2*math.pi*440*i/16000)))
                               for i in range(16000)))

if __name__=="__main__":
    import argparse
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("new_directory",type=Path)
    make_fixtures(parser.parse_args().new_directory)
