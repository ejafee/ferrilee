"""Compare Filee 2.6.0 and a feature-preserving candidate in disposable profiles."""

from __future__ import annotations
import argparse
from collections import Counter
from dataclasses import dataclass
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import signal
import statistics
import subprocess
import sys
import threading
import time
import zipfile
from typing import Any

from fixtures import make_fixtures
from inspect_outputs import collect, digest, inventory_zip, payload_diff, _hash_stream


PIN = "2.6.0"
WIN_PORTABLE_SHA = "2ef292df94144f5951c81c5f8c1f8bb801a23f6b1ca04d5ec5c74f82c11d6d5f"
ROUTES = ("png", "webp", "apng", "svg", "pdf", "docx", "hwpx", "hwp", "xls", "xlsx", "csv",
          "odt", "pptx", "md", "html", "eml", "mhtml", "epub", "zip", "rar", "7z", "iso",
          "wav", "flac", "mp4", "mov", "ps", "eps", "srt", "dxf", "gcode", "obj", "canvas",
          "geojson", "vcf", "ics", "json", "yaml")
VARS = dict(LANG="C.UTF-8", LC_ALL="C.UTF-8")
READY = {"installed", "owncopy"}
class CheckError(Exception):
    pass


class CandidateError(CheckError):
    """A candidate failure after the matching baseline precondition passed."""


@dataclass(frozen=True)
class Case:
    id: str
    args: tuple[str, ...]
    suffixes: tuple[str, ...] = ()
    exit_code: int = 0
    error_key: str | None = None
    counts: tuple[int, int, int] | None = None
    conflict: str | None = None
    engines: tuple[str, ...] = ()
    dates: bool = False
    event_stream: bool = False
    names: tuple[str, ...] = ()


CASES = (
    Case("image-alpha-default", ("photo.png", "--to", "webp"), (".webp",), counts=(1,0,0), names=("photo.webp",)),
    Case("image-opts-and-events", ("photo.png", "--to", "jpg", "--quality", "71"), (".jpg",), counts=(1,0,0), event_stream=True),
    Case("unicode-and-space", ("photo 2 (図).PNG", "--to", "webp"), (".webp",), counts=(1,0,0)),
    Case("dash-name", ("--to", "webp", "--", "--literal.png"), (".webp",), counts=(1,0,0)),
    Case("image-recursive-batch", ("batch/*.png", "--recursive", "--to", "webp"), (".webp",".webp"), counts=(2,0,0)),
    Case("conflict-suffix", ("photo.png", "--to", "webp"), (".webp",".webp"), counts=(1,0,0), conflict="suffix", names=("photo (2).webp","photo.webp")),
    Case("conflict-skip", ("photo.png", "--to", "webp", "--skip"), (".webp",), counts=(0,1,0), conflict="skip", names=("photo.webp",)),
    Case("conflict-overwrite", ("photo.png", "--to", "webp", "--overwrite"), (".webp",), counts=(1,0,0), conflict="overwrite", names=("photo.webp",)),
    Case("keep-source-date", ("photo.png", "--to", "webp", "--keep-dates"), (".webp",), counts=(1,0,0), dates=True),
    Case("nested-zip-wrapper", ("photo.png", "--to", "webp", "--zip"), (".zip",), counts=(1,0,0)),
    Case("image-corrupt", ("broken.png", "--to", "webp"), (), 1, counts=(0,0,1)),
    Case("bad-target", ("photo.png", "--to", "unused-format-qa"), (), 2, "cli.unknown_format"),
    Case("missing-input", ("photo.png", "none.png", "--to", "webp"), (), 2, "cli.not_found"),
    Case("unknown-preset", ("photo.png", "--preset", "unused-preset-qa"), (), 2, "cli.unknown_preset"),
    Case("no-files", ("empty", "--to", "webp"), (), 3, "cli.no_files"),
    Case("pdf-select-page", ("pages.pdf", "--to", "png", "--pages", "2"), (".png",), counts=(1,0,0)),
    Case("pdf-split", ("pages.pdf", "--to", "pdf", "--split-every", "1"), (".pdf",".pdf"), counts=(1,0,0)),
    Case("pdf-merge-sort", ("pdf-order", "--preset", "merge-pdf", "--sort", "name"), (".pdf",), counts=(2,0,0)),
    Case("archive-extract", ("bundle.zip", "--to", "folder"), (".bin",".txt",".txt"), counts=(1,0,0)),
    Case("archive-7z", ("bundle.zip", "--to", "7z"), (".7z",), counts=(1,0,0)),
    Case("spreadsheet", ("sheet.csv", "--to", "xlsx"), (".xlsx",), counts=(1,0,0)),
    Case("docx-layout", ("report.docx", "--to", "pdf"), (".pdf",), counts=(1,0,0)),
    Case("document-export", ("note.md", "--to", "docx"), (".docx",), counts=(1,0,0)),
    Case("hwp-xml-export", ("note.md", "--to", "hwpx"), (".hwpx",), counts=(1,0,0)),
    Case("ebook-export", ("note.md", "--to", "epub"), (".epub",), counts=(1,0,0)),
    Case("json-to-csv", ("table.json", "--to", "csv"), (".csv",), counts=(1,0,0)),
    Case("yaml-to-json", ("values.yaml", "--to", "json"), (".json",), counts=(1,0,0)),
    Case("subtitles", ("cue.srt", "--to", "vtt"), (".vtt",), counts=(1,0,0)),
    Case("contacts", ("contact.vcf", "--to", "csv"), (".csv",), counts=(1,0,0)),
    Case("calendar", ("calendar.ics", "--to", "csv"), (".csv",), counts=(1,0,0)),
    Case("email-attachments", ("letter.eml", "--to", "zip"), (".zip",), counts=(1,0,0)),
    Case("canvas", ("board.canvas", "--to", "svg"), (".svg",), counts=(1,0,0)),
    Case("vector-pdf", ("shape.svg", "--to", "pdf"), (".pdf",), counts=(1,0,0)),
    Case("geojson-kml", ("features.geojson", "--to", "kml"), (".kml",), counts=(1,0,0)),
    Case("model", ("triangle.obj", "--to", "stl"), (".stl",), counts=(1,0,0)),
    Case("toolpath-preview", ("sample.gcode", "--to", "svg"), (".svg",), counts=(1,0,0)),
    Case("ffmpeg-lossless-audio", ("sample.wav", "--to", "flac"), (".flac",), counts=(1,0,0), engines=("ffmpeg",)),
    Case("ghostscript-eps", ("plot.eps", "--to", "pdf"), (".pdf",), counts=(1,0,0), engines=("ghostscript",)),
    Case("pandoc-markup", ("note.rst", "--to", "html"), (".html",), counts=(1,0,0), engines=("pandoc",)),
    Case("libreoffice-office", ("note.rtf", "--to", "odt"), (".odt",), counts=(1,0,0), engines=("libreoffice",)),
    Case("weasyprint-layout", ("note.md", "--to", "pdf"), (".pdf",), counts=(1,0,0), engines=("weasyprint",)),
)


def safe_write(path, data):
    path.write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def filename_map(root, times=False):
    return {str(p.relative_to(root)): (digest(p), p.stat().st_mtime_ns) if times else digest(p)
            for p in root.rglob("*") if p.is_file()}


class Build:
    def __init__(self, executable: Path, lab: Path, timeout: float, pin_binary: bool):
        self.exe = executable.resolve(strict=True)
        if not self.exe.is_file():
            raise CheckError(f"Executable required: {self.exe}")
        self.lab = lab.resolve()
        self.lab.mkdir()
        for name in ("program-state", "temp", "inventory", "cases"):
            (self.lab / name).mkdir()
        self.env = dict(os.environ, **VARS, FILEE_DATA_DIR=str(self.lab/"program-state"),
                        TMP=str(self.lab/"temp"), TEMP=str(self.lab/"temp"), TMPDIR=str(self.lab/"temp"))
        self.timeout = timeout
        self.pin_binary = pin_binary
        self.version = ""
        self.metadata: dict[str, Any] = {}

    def run(self, cwd, args, measure=False):
        start = time.perf_counter()
        # Filee never gets a stdin password or arbitrary commands; inputs are synthetic and local.
        run = subprocess.Popen([str(self.exe), *args], cwd=cwd, env=self.env,
                               stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                               start_new_session=os.name != "nt",
                               creationflags=subprocess.CREATE_NEW_PROCESS_GROUP if os.name=="nt" else 0)
        stats = {"sample_count": 0, "max_sampled_working_set_bytes": None, "max_sampled_private_bytes": None}
        stop = threading.Event()
        worker = None
        ps = None
        if measure:
            try:
                import psutil as ps
            except ImportError:
                pass
            if ps is not None:
                def sample():
                    try:
                        parent = ps.Process(run.pid)
                        while not stop.is_set():
                            if run.poll() is not None:
                                break
                            processes = [parent, *parent.children(recursive=True)]
                            rss, private, private_ok = 0, 0, True
                            for proc in processes:
                                try:
                                    memory = proc.memory_info()
                                    rss += memory.rss
                                    if hasattr(memory, "private"):
                                        private += memory.private
                                    else:
                                        private_ok = False
                                except (ps.AccessDenied, ps.NoSuchProcess):
                                    private_ok = False
                            stats["sample_count"] += 1
                            stats["max_sampled_working_set_bytes"] = max(stats["max_sampled_working_set_bytes"] or 0, rss)
                            if private_ok:
                                stats["max_sampled_private_bytes"] = max(stats["max_sampled_private_bytes"] or 0, private)
                            stop.wait(.025)
                    except (ps.AccessDenied, ps.NoSuchProcess):
                        pass
                worker = threading.Thread(target=sample, daemon=True)
                worker.start()
        try:
            stdout, stderr = run.communicate(timeout=self.timeout)
        except subprocess.TimeoutExpired as exc:
            if os.name != "nt":
                try:
                    os.killpg(run.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
            else:
                # Kill this harness-launched command only; child engines may remain when no job object is available.
                if ps is not None:
                    try:
                        for child in ps.Process(run.pid).children(recursive=True):
                            child.kill()
                    except (ps.AccessDenied, ps.NoSuchProcess):
                        pass
                run.kill()
            # Do not block on redirected pipe handles potentially inherited by an orphan child.
            for pipe in (run.stdout, run.stderr):
                if pipe:
                    pipe.close()
            run.wait(timeout=5)
            raise CheckError(f"{' '.join(args)} timed out after {self.timeout:g}s; check any engine child in this disposable run") from exc
        finally:
            stop.set()
            if worker:
                worker.join(timeout=1)
        return {"exit": run.returncode, "out": stdout.decode("utf-8-sig", errors="replace"),
                "err": stderr.decode("utf-8-sig", errors="replace"), "seconds": round(time.perf_counter()-start, 6), **stats}

    def norm(self, data, case=None):
        tokens = [(str(self.lab/"program-state"), "<PROFILE>"), (str(self.exe.parent), "<PACKAGE>"),
                  (str(self.lab/"temp"), "<TEMP>"), (str(self.lab), "<LAB>")]
        if case:
            tokens.insert(0,(str(case),"<CASE>"))
        if isinstance(data, str):
            for path, label in tokens:
                data = re.sub(re.escape(path), lambda _: label, data, flags=re.I if os.name=="nt" else 0)
            return data.replace("\\", "/") if any(label in data for _,label in tokens) else data
        if isinstance(data, list):
            return [self.norm(item,case) for item in data]
        if isinstance(data, dict):
            return {k:self.norm(v,case) for k,v in data.items()}
        return data

    def parse(self, result, details, expect=None):
        if expect is not None and result["exit"] != expect:
            raise CheckError(f"{details}: expected exit {expect}, got {result['exit']}: {result['out'][:400]} {result['err'][:400]}")
        try:
            return json.loads(result["out"])
        except ValueError as exc:
            raise CheckError(f"{details}: cannot parse CLI JSON: {result['out'][:400]} {result['err'][:400]}") from exc

    def profile(self, routes, offline, required):
        result = self.run(self.lab, ["version"])
        self.version = result["out"].strip()
        if result["exit"] or not self.version:
            raise CheckError(f"Cannot read version: {result}")
        if self.pin_binary and self.version != f"filee {PIN}":
            raise CheckError(f"Baseline must be official filee {PIN}; saw {self.version!r}")
        setup = []
        for engine, archive in offline.items():
            args = ["engines","install",engine,"--from",str(archive),"--json","--quiet"]
            result = self.run(self.lab,args)
            doc = self.parse(result, f"offline engine {engine}", 0)
            # An already installed package may be skipped. This is not proof of offline provisioning.
            if doc.get("state") != "installed":
                raise CheckError(f"offline install for {engine} did not install into scratch: {doc}")
            setup.append(self.norm(doc))

        def grab(name, command):
            doc = self.parse(self.run(self.lab, command + ["--json"]), " ".join(command), 0)
            safe_write(self.lab / "inventory" / f"{name}.json", self.norm(doc))
            return doc

        formats = grab("formats",["formats"])
        presets = grab("presets",["presets"])
        engines = grab("engines",["engines"])
        found = {row["id"]: row for row in engines["engines"]}
        absent = [engine for engine in required if found.get(engine,{}).get("status") not in READY]
        if absent:
            raise CheckError(f"Required engines are not listed as ready: {', '.join(absent)}")
        known = {row["id"] for row in formats["formats"]}
        if bad := [name for name in known if not re.fullmatch(r"[a-z0-9][a-z0-9_-]*",name)]:
            raise CheckError(f"unexpected format ID spelling: {bad}")
        chosen = sorted(known) if routes == "all" else [id_ for id_ in (("png","pdf","docx","zip","wav","md") if routes=="quick" else ROUTES) if id_ in known]
        print(f"{self.lab.name}: {self.version} ({len(known)} formats, inspecting routes for {len(chosen)})",flush=True)
        found_routes = {id_: grab(f"format-{id_}", ["formats",id_]) for id_ in chosen}
        self.metadata = self.norm(dict(formats=formats,presets=presets,engines=engines,routes=found_routes,
                                       offline_install=setup))
        return {engine for engine,row in found.items() if row.get("status") in READY}

    def convert_case(self, case, fixtures, measure=False):
        box = self.lab / "cases" / case.id
        box.mkdir()
        intake, output = box / "input", box / "output"
        shutil.copytree(fixtures,intake,copy_function=shutil.copy2)
        output.mkdir()
        source_mtime = 1580601600.0
        if case.dates:
            os.utime(intake/"photo.png", (source_mtime,source_mtime))
        inputs = filename_map(intake,times=True)
        guard = b"QA: do not overwrite this seeded filename\n"
        if case.conflict:
            (output/"photo.webp").write_bytes(guard)
        args = ("convert", "--json", *( () if case.event_stream else ("--quiet",) ),
                "-o",str(output), *case.args)
        result = self.run(intake, args, measure=measure)
        safe_write(box/"result.json", self.norm(result,box))
        payloads = collect(output)
        actual = self.parse(result, case.id, case.exit_code)
        if case.error_key and actual.get("errorKey") != case.error_key:
            raise CheckError(f"{case.id}: expected errorKey {case.error_key}; got {actual.get('errorKey')}")
        if case.counts and tuple(actual.get(k) for k in ("converted","skipped","failed")) != case.counts:
            raise CheckError(f"{case.id}: expected converted/skipped/failed {case.counts}; got {actual}")
        found = tuple(sorted(Path(name).suffix.lower() for name in payloads))
        if found != tuple(sorted(case.suffixes)):
            raise CheckError(f"{case.id}: expected {case.suffixes}; produced {list(payloads)}")
        if case.names and tuple(sorted(payloads)) != tuple(sorted(case.names)):
            raise CheckError(f"{case.id}: unexpected filenames: {list(payloads)}")
        if filename_map(intake,times=True) != inputs:
            raise CheckError(f"{case.id}: Filee changed or deleted a source, or produced output outside -o")
        events = []
        if case.event_stream:
            try:
                events = [json.loads(row) for row in result["err"].splitlines() if row.strip()]
            except ValueError as exc:
                raise CheckError(f"{case.id}: invalid CLI JSON event stream") from exc
            finals = [e for e in events if e.get("event") == "file"]
            if len(finals) != len(actual.get("files",[])):
                raise CheckError(f"{case.id}: missing file events")
            for event in events:
                if event.get("event") not in ("file","progress"):
                    raise CheckError(f"{case.id}: unrecognized event: {event}")
                if event["event"]=="progress" and not 0 <= event.get("fraction",-1) <= 1:
                    raise CheckError(f"{case.id}: invalid progress fraction")
            events = finals
        elif result["err"].strip() and case.exit_code == 0:
            raise CheckError(f"{case.id}: --quiet sent unexpected stderr: {result['err'][:320]}")
        if case.conflict:
            changed = (output/"photo.webp").read_bytes()!=guard
            if changed != (case.conflict=="overwrite"):
                raise CheckError(f"{case.id}: incorrect handling of pre-existing output")
        if case.dates and any(abs((output/name).stat().st_mtime-source_mtime)>2 for name in payloads):
            raise CheckError(f"{case.id}: failed to preserve source modification time")
        for item in actual.get("files",[]):
            src = Path(item["source"])
            if not src.is_relative_to(intake) or ".." in src.parts or not src.resolve().is_relative_to(intake.resolve()):
                raise CheckError(f"{case.id}: unexpected input in result: {src}")
            for name in item["outputs"]:
                p = Path(name)
                if not p.is_relative_to(output) or ".." in p.parts or not p.resolve().is_relative_to(output.resolve()) or not p.exists():
                    raise CheckError(f"{case.id}: result points outside outputs or missing output: {p}")
        return {"outcome": self.norm(dict(json=actual, finalized_events=events),box),
                "payloads": payloads,
                "timing": {k:v for k,v in result.items() if k not in ("out","err","exit")}}


def diff_json(a,b,path=""):
    if type(a) != type(b):
        yield path
    elif isinstance(a,dict):
        for key in sorted(a.keys() | b.keys()):
            if key not in a or key not in b: yield f"{path}/{key}"
            else: yield from diff_json(a[key],b[key],f"{path}/{key}")
    elif a!=b:
        yield path


def packages(args, report):
    if not args.baseline_zip and not args.candidate_zip:
        return {"status": "NOT RUN; pass both matching Windows x64 portable ZIPs"}
    if not args.baseline_zip or not args.candidate_zip:
        raise CheckError("Specify both --baseline-zip and --candidate-zip")
    a = inventory_zip(args.baseline_zip)
    if a["sha256"] != WIN_PORTABLE_SHA:
        raise CheckError(f"Baseline ZIP is not the official Filee {PIN} win-x64 portable: {a['sha256']}")
    try:
        b=inventory_zip(args.candidate_zip)
    except (OSError,ValueError,zipfile.BadZipFile) as exc:
        raise CandidateError(f"candidate portable ZIP invalid: {exc}") from exc
    baseline, candidate = a.pop("entries"),b.pop("entries")
    if not args.self_check and a["sha256"]==b["sha256"]:
        raise CheckError("Both ZIPs are identical; use --self-check to validate the harness")
    mandatory = ("filee.exe","filee-cli.exe","cli/filee.cmd","filee.portable",
                 "fileeexplorermenu.dll","fileeexplorermenu.msix",
                 "engines/rhwp/rhwp.exe","engines/7zip/7z.exe","engines/7zip/7z.dll",
                 "engines/rhwp/license","engines/7zip/license.txt")
    missing = [p for p in mandatory if p not in {name.casefold() for name in candidate}]
    if missing:
        report["regressions"].append(["package.entry_points",missing])
    package_profile = lambda build: sorted(name for name in build if name.split("/")[0].casefold()=="data")
    if extra := package_profile(candidate):
        report["regressions"].append(["package.shipped_writable_profile",extra])
    return dict(baseline=a,candidate=b,removed=sorted(baseline.keys()-candidate.keys()),
                added=sorted(candidate.keys()-baseline.keys()), changed=sorted(
                    name for name in baseline.keys() & candidate.keys() if baseline[name]!=candidate[name]),
                transfer_bytes_saved=a["zip_bytes"]-b["zip_bytes"],
                logical_bytes_saved=a["logical_bytes"]-b["logical_bytes"])


def match_extracted_cli(archive, executable):
    with zipfile.ZipFile(archive) as bundle:
        names = [name for name in bundle.namelist() if name.lower()=="filee-cli.exe"]
        if len(names)!=1:
            raise CheckError(f"expected exactly one filee-cli.exe in {archive}")
        with bundle.open(names[0]) as member:
            expected = _hash_stream(member)
    if digest(executable) != expected:
        raise CheckError(f"the CLI provided was not extracted from its supplied ZIP: {executable}")


def split_engine(name):
    engine, sep, path = name.partition("=")
    if not sep or not re.fullmatch("[a-z0-9-]+",engine):
        raise argparse.ArgumentTypeError("expected ENGINE=PATH_TO_CHECKSUM_PINNED_OFFLINE_FILES")
    try: return engine, Path(path).resolve(strict=True)
    except OSError as exc: raise argparse.ArgumentTypeError(str(exc)) from exc


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--baseline",type=Path,required=True,help="actual filee-cli executable from the verified 2.6.0 release")
    p.add_argument("--candidate",type=Path,required=True,help="actual candidate filee-cli executable")
    p.add_argument("--out",type=Path,required=True,help="new writable result directory; never reused")
    p.add_argument("--baseline-zip",type=Path)
    p.add_argument("--candidate-zip",type=Path)
    p.add_argument("--routes",choices=("quick","representative","all"),default="representative")
    p.add_argument("--only",action="append",default=[],help="restrict to named cases; not full smoke coverage")
    p.add_argument("--quick",action="store_true",help="short test subset; inventories still compared")
    p.add_argument("--timeout",type=float,default=120,help="seconds per engine/metadata/conversion command")
    p.add_argument("--offline-files",type=split_engine,action="append",default=[],help="explicitly install one optional engine into each disposable profile using only locally staged files")
    p.add_argument("--require-engine",action="append",default=[],help="fail if engine is not reported ready in both profiles")
    p.add_argument("--offline-attested",action="store_true",help="you have verified this test VM cannot reach the Internet; this script does not change network settings")
    p.add_argument("--benchmark-pairs",type=int,default=0,help="extra alternating active CLI measurements, only after no regressions")
    p.add_argument("--self-check",action="store_true",help="allow same executables/archives for harness validation; not proof of improvement")
    args=p.parse_args()
    if not 1 <= args.timeout <= 3600 or not 0 <= args.benchmark_pairs <= 20:
        p.error("timeout must be 1–3600 and benchmark pairs 0–20")
    if args.offline_files and not args.offline_attested:
        p.error("offline engine installation requires --offline-attested after isolating the disposable VM")
    if len(args.offline_files)!=len(dict(args.offline_files)):
        p.error("pass only one offline package folder per engine")
    known_ids={c.id for c in CASES}
    if unknown:=set(args.only)-known_ids:
        p.error(f"unknown --only cases: {', '.join(sorted(unknown))}")
    if not args.self_check and args.baseline.resolve()==args.candidate.resolve():
        p.error("same CLI specified on both sides; use --self-check only for calibration")
    try:
        args.out.mkdir(parents=False,exist_ok=False)
    except OSError as exc:
        p.error(str(exc))
    report=dict(scope="calibration" if args.self_check else "CLI smoke (not GUI/native RAM certification)",
                platform=sys.platform, baseline_pin=PIN, offline_environment_attested=args.offline_attested,
                baseline_nonmutating_archive_match="Not checked; version string only", cases={}, regressions=[], blockers=[])
    fixtures=args.out/"fixtures"
    paired=[]
    try:
        make_fixtures(fixtures)
        report["package"]=packages(args,report)
        if args.baseline_zip:
            if os.name=="nt" and args.baseline.suffix.lower()==".exe" and args.candidate.suffix.lower()==".exe":
                match_extracted_cli(args.baseline_zip,args.baseline)
                try:
                    match_extracted_cli(args.candidate_zip,args.candidate)
                except (CheckError,OSError,ValueError,zipfile.BadZipFile) as exc:
                    raise CandidateError(str(exc)) from exc
                report["baseline_nonmutating_archive_match"]="Pinned archive SHA-256 and both launcher hashes from member bytes verified"
            else:
                report["baseline_nonmutating_archive_match"]="Pinned Windows ZIP SHA-256 verified separately; non-Windows CLI build not from this package"
        baseline=Build(args.baseline,args.out/"baseline",args.timeout,True)
        candidate=Build(args.candidate,args.out/"candidate",args.timeout,False)
        paired=[baseline,candidate]
        offline=dict(args.offline_files)
        route_scope = "quick" if args.quick and args.routes=="representative" else args.routes
        required = set(args.require_engine) | set(offline)
        ready = [baseline.profile(route_scope, offline, required)]
        try:
            ready.append(candidate.profile(route_scope, offline, required))
        except (CheckError,OSError,ValueError,KeyError) as exc:
            raise CandidateError(f"candidate inventory or offline engine setup failed: {exc}") from exc
        report["version"]={label:b.version for label,b in zip(("baseline","candidate"),paired)}
        report["executable_sha256"]={label:digest(b.exe) for label,b in zip(("baseline","candidate"),paired)}
        if not args.self_check and report["executable_sha256"]["baseline"] == report["executable_sha256"]["candidate"]:
            # Filee.exe may have changed, even if the shared CLI host did not. Keep this as context, not a regression.
            report["same_cli_exe_note"]="CLI launcher hashes match. Shared libraries and GUI can still differ."
        report["ready_engines"]={label:sorted(e) for label,e in zip(("baseline","candidate"),ready)}
        if differences:=list(diff_json(baseline.metadata,candidate.metadata)):
            report["regressions"].append(["metadata.formats_presets_routes_engines",differences[:90]])
        for case in CASES:
            if args.only and case.id not in args.only: continue
            if not args.only and args.quick and case.id not in {"image-alpha-default","archive-extract","spreadsheet","pdf-split","yaml-to-json","ffmpeg-lossless-audio"}:continue
            if case.engines and not set(case.engines) <= ready[0]:
                report["cases"][case.id]={"status":"NOT RUN", "reason":"Baseline optional engine is unavailable: "+", ".join(case.engines)}
                continue
            if case.engines and not set(case.engines) <= ready[1]:
                report["cases"][case.id]={"status":"REGRESSION", "reason":"Candidate lost a baseline-ready optional engine"}
                report["regressions"].append([case.id,"candidate could not run a baseline-ready engine"])
                continue
            try: a=baseline.convert_case(case,fixtures)
            except (CheckError,OSError,ValueError,KeyError) as exc:
                report["cases"][case.id]={"status":"BASELINE BLOCKER","reason":str(exc)}
                report["blockers"].append([case.id,str(exc)])
                print(f"BASELINE BLOCKER: {case.id}: {exc}",flush=True)
                continue
            try:
                b=candidate.convert_case(case,fixtures)
                problems = list(diff_json(a["outcome"],b["outcome"]))
                problems.extend(payload_diff(a["payloads"],b["payloads"]))
            except (CheckError,OSError,ValueError,KeyError) as exc:
                b=None
                problems=[str(exc)]
            if problems:
                report["cases"][case.id]={"status":"REGRESSION or review", "differences":problems, "baseline":a,"candidate":b}
                report["regressions"].append([case.id,problems])
                print(f"REVIEW: {case.id}: {'; '.join(problems)}",flush=True)
            else:
                report["cases"][case.id]={"status":"PASS","baseline":a,"candidate":b}
                print(f"PASS: {case.id}",flush=True)
        # A matching status is not coverage of actual behavior. Keep this distinction in the JSON.
        engine_checks = {}
        for row in baseline.metadata["engines"]["engines"]:
            engine = row["id"]
            executed = {c.id: report["cases"][c.id]["status"] for c in CASES
                        if engine in c.engines and c.id in report["cases"]}
            engine_checks[engine] = {"listed_ready": [engine in found for found in ready],
                                     "dependent_fixture_status": executed or "not exercised by selected CLI cases"}
        report["optional_engine_coverage"] = engine_checks
        if args.benchmark_pairs and not report["regressions"] and not report["blockers"]:
            samples=[[],[]]
            for repeat in range(args.benchmark_pairs):
                for i in ([0,1] if repeat%2==0 else [1,0]):
                    case=Case(f"perf-image-{repeat+1:02d}",
                              ("bench-images/*.png","--sort","name","--to","webp","--quality","90"),
                              (".webp",)*3,counts=(3,0,0))
                    samples[i].append(paired[i].convert_case(case,fixtures,measure=True))
                aa,bb=(samples[i][-1] for i in (0,1))
                if differences:=list(diff_json(aa["outcome"],bb["outcome"])) + payload_diff(aa["payloads"],bb["payloads"]):
                    report["regressions"].append([case.id,differences])
                    break
            report["cli_benchmark"]={label:{
                "timings":[r["timing"] for r in trial],
                "median_seconds":statistics.median(r["timing"]["seconds"] for r in trial),
                "warm_run_order":"alternating AB/BA; not cold cache; sample sums can double-count shared pages"
            } for label,trial in zip(("baseline","candidate"),samples) if trial}
    except CandidateError as exc:
        report["regressions"].append(["candidate package or inventory",str(exc)])
    except (CheckError,OSError,ValueError,KeyError,zipfile.BadZipFile) as exc:
        report["blockers"].append(["baseline/setup or run",str(exc)])
    finally:
        report["counts"]=Counter(v["status"] for v in report["cases"].values())
        safe_write(args.out/"report.json",report)
        print(json.dumps(report["counts"],ensure_ascii=False),flush=True)
        print(f"Report: {args.out/'report.json'}; regressions={len(report['regressions'])}, blockers={len(report['blockers'])}",flush=True)
    return 3 if report["blockers"] else 1 if report["regressions"] else 0


if __name__=="__main__":
    sys.exit(main())
