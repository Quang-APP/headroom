#!/usr/bin/env python3
"""Exercise the actual packaged MCP executable over stdio. No third-party dependencies."""
import argparse
import base64
import json
import math
import os
import pathlib
import queue
import struct
import subprocess
import tempfile
import threading
import time
import wave

def idle_stats(pid):
    proc = pathlib.Path(f"/proc/{pid}")
    if not proc.exists():
        return None
    status = dict(line.split(":", 1) for line in (proc / "status").read_text().splitlines() if ":" in line)
    # Skip comm (which can contain spaces).
    fields = (proc / "stat").read_text().rsplit(")", 1)[1].split()
    fds = [os.readlink(x) for x in (proc / "fd").iterdir()]
    children = []
    for candidate in pathlib.Path("/proc").iterdir():
        if candidate.name.isdigit():
            try:
                if (candidate / "stat").read_text().rsplit(")",1)[1].split()[1] == str(pid): children.append(candidate.name)
            except (OSError, IndexError): pass
    return {"rss_kib": int(status["VmRSS"].split()[0]), "threads": int(status["Threads"]),
            "cpu_ticks": int(fields[11]) + int(fields[12]),
            "socket_count": sum(x.startswith("socket:") for x in fds), "children": len(children)}

class Client:
    def __init__(self, exe, root, library=None, version="2025-11-25"):
        self.exe = exe
        args = [str(exe), "--root", str(root), "--max-render-seconds", "10"]
        if library is not None:
            args += ["--library", str(library)]
        started = time.perf_counter()
        self.p = subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=subprocess.PIPE, text=True, encoding="utf-8", bufsize=1)
        self.responses = queue.Queue()
        self.errors = []
        self.i = 0
        def read():
            try:
                for line in self.p.stdout:
                    self.responses.put(json.loads(line))
            except Exception as exc:
                self.responses.put(exc)
        threading.Thread(target=read, daemon=True).start()
        threading.Thread(target=lambda: self.errors.extend(self.p.stderr), daemon=True).start()
        self.init = self.request("initialize", {"protocolVersion":version,"clientInfo":{"name":"headroom-stdio-smoke","version":"1"},"capabilities":{}})
        self.latency_ms = (time.perf_counter()-started)*1000
        assert self.init["protocolVersion"] == version
        self.notify("notifications/initialized")
    def notify(self, method, params=None):
        self.p.stdin.write(json.dumps({"jsonrpc":"2.0","method":method,"params":params or {}})+"\n")
        self.p.stdin.flush()
    def request(self, method, params=None, expect_error=False):
        self.i += 1
        self.p.stdin.write(json.dumps({"jsonrpc":"2.0","id":self.i,"method":method,"params":params or {}})+"\n")
        self.p.stdin.flush()
        reply = self.responses.get(timeout=90)
        if isinstance(reply, Exception):
            raise reply
        assert reply["id"] == self.i and reply["jsonrpc"] == "2.0", reply
        if expect_error:
            assert "error" in reply, reply
            return reply["error"]
        assert "result" in reply, reply
        return reply["result"]
    def call(self, name, args=None, error=False):
        r = self.request("tools/call", {"name":"headroom_"+name,"arguments":args or {}})
        if error:
            assert r["isError"], (name,r)
            return r["content"][0]["text"]
        assert not r["isError"], (name,r)
        v = r.get("structuredContent") or json.loads(r["content"][0]["text"])
        for c in r["content"]:
            if c["type"] == "audio":
                assert c["mimeType"]=="audio/wav"
                raw=base64.b64decode(c["data"]);assert raw[:4]==b"RIFF" and raw[8:12]==b"WAVE"
                v["verified_preview_bytes"]=len(raw)
        return v
    def close(self):
        if self.p.stdin and not self.p.stdin.closed:
            self.p.stdin.close()
        try:
            code=self.p.wait(timeout=5)
            assert code==0, (code,self.errors)
        finally:
            if self.p.poll() is None:
                self.p.kill()
                self.p.wait()

def make_tone(path):
    # Pure diagnostic oscillator, no song or third-party material.
    with wave.open(str(path),"wb") as wav:
        wav.setnchannels(1);wav.setsampwidth(2);wav.setframerate(44100)
        wav.writeframes(b"".join(struct.pack("<h",round(5000*math.sin(2*math.pi*440*i/44100))) for i in range(4410)))

def main():
    ap=argparse.ArgumentParser();ap.add_argument("binary");ap.add_argument("--report");ap.add_argument("--keep-demo")
    ns=ap.parse_args();exe=pathlib.Path(ns.binary).resolve();assert exe.is_file(),exe
    report={"binary_bytes":exe.stat().st_size,"version":subprocess.check_output([str(exe),"--version"],text=True).strip()}
    cases=[]
    def ok(name): cases.append(name);print("PASS",name,flush=True)
    with tempfile.TemporaryDirectory(prefix="headroom-mcp-test-") as tmp:
        d=pathlib.Path(tmp);root=d/"workspace";root.mkdir();lib=d/"library";lib.mkdir();outside=d/"outside.wav";make_tone(outside);tone=lib/"tone.wav";make_tone(tone)
        c=Client(exe,root,lib)
        try:
            report["startup_initialize_ms"]=c.latency_ms
            a=idle_stats(c.p.pid)
            if a:
                time.sleep(2)
                b=idle_stats(c.p.pid)
                assert b["socket_count"]==0 and b["children"]==0 and b["threads"]<=2,(a,b)
                assert b["cpu_ticks"]-a["cpu_ticks"]<=1,(a,b)
                report["idle_before_tools"]={**b,"cpu_ticks_over_2s":b["cpu_ticks"]-a["cpu_ticks"]}
            ok("initialize, idle stdio and no audio/network/child workers")
            tools=c.request("tools/list")["tools"];report["tools"]=len(tools)
            assert len(tools)==14 and all(t["inputSchema"]["type"]=="object" for t in tools)
            c.request("unknown-method",expect_error=True)
            catalog=c.call("device_catalog",{"kind":"wave"})
            assert catalog["parameters"] and catalog["presets"]
            report["native_wave_parameters"]=len(catalog["parameters"])
            ok("discoverable native device catalog and 14 typed tools")
            v=c.call("project_create",{"name":"MCP diagnostic","tempo":120})
            p=v["initial_pattern_id"];rev=v["revision"]
            assert v["ticks_per_quarter"]==960
            edited=c.call("edit",{"revision":rev,"edits":[
                {"op":"add_channel","name":"Diagnostic oscillator","kind":"wave","alias":"tone"},
                {"op":"notes","pattern":p,"channel":"tone","mode":"replace","notes":[{"t":0,"len":960,"key":69,"vel":0.3},{"t":1200,"len":480,"key":70,"vel":0.2}]},
                {"op":"add_effect","track":1,"kind":"limiter","alias":"limiter"},
                {"op":"place_clip","kind":"pattern","source":p,"lane":0,"t":0,"alias":"clip"},
                {"op":"add_automation","name":"Level","target":{"kind":"channel_volume","channel":"tone"},"points":[{"t":0,"v":0.2},{"t":960,"v":0.4}],"alias":"auto"},
                {"op":"place_clip","kind":"curve","source":"auto","lane":1,"t":0},
                {"op":"markers","markers":[{"t":0,"name":"Diagnostic start"}]}
            ]})
            rev=edited["project"]["revision"];tone_id=edited["aliases"]["tone"]
            report["project_summary"]=edited["project"]
            notes=c.call("project_inspect",{"section":"notes","id":p,"channel":tone_id,"limit":1})
            assert notes["items"][0]["key"]==69 and notes["next_offset"]==1
            assert c.call("project_inspect",{"section":"notes","id":p,"channel":tone_id,"offset":1})["items"][0]["key"]==70
            ok("atomic alias-based graph edit, automation and paginated piano roll")
            bad=c.call("edit",{"revision":rev,"edits":[{"op":"add_pattern","name":"must rollback"},{"op":"song","tempo":9999}]},error=True)
            assert "transaction not applied" in bad
            assert c.call("project_inspect")["revision"]==rev
            c.call("edit",{"revision":rev-1,"edits":[{"op":"song","tempo":90}]},error=True)
            u=c.call("undo",{"revision":rev});assert u["counts"]["notes"]==0
            rr=c.call("redo",{"revision":u["revision"]});assert rr["counts"]["notes"]==2
            rev=rr["revision"];ok("rollback, stale revision and undo/redo")
            media=c.call("asset_inspect",{"path":"@/tone.wav"})
            assert media["frames"]==4410 and media["channels"]==1
            c.call("asset_inspect",{"path":str(outside)},error=True)
            try:
                link=root/"escape.wav";link.symlink_to(outside)
            except OSError:
                pass
            else:
                c.call("asset_inspect",{"path":str(link)},error=True)
            imp=c.call("edit",{"revision":rev,"edits":[{"op":"import_audio","name":"Sample diagnostic","path":"@/tone.wav","alias":"audio"},{"op":"place_clip","kind":"audio","source":"audio","lane":2,"t":2300}]})
            rev=imp["project"]["revision"];ok("bounded native media import; outside-root and symlink escapes rejected")
            # SFZ nested include must be checked in actual native rendering, not just its outer filename.
            sfz=root/"unsafe.sfz";(d/"outside.sfz").write_text("<region> sample=outside.wav key=60\n");sfz.write_text('#include "../outside.sfz"\n<region> sample=../outside.wav key=60\n')
            badset=c.call("edit",{"revision":rev,"edits":[{"op":"add_channel","name":"Unsafe SFZ","kind":"keys","sample":str(sfz)}]})
            badrev=badset["project"]["revision"];failure=c.call("project_render",{"revision":badrev,"sample_rate":22050,"tail_seconds":0},error=True);assert "outside configured" in failure,failure
            rev=c.call("undo",{"revision":badrev})["revision"]
            ok("native SFZ include sandbox enforcement")
            safe=root/"valid.sfz";safe.write_text('<region> sample=../library/tone.wav key=69\n')
            safe_set=c.call("edit",{"revision":rev,"edits":[{"op":"add_channel","name":"Scoped SFZ","kind":"keys","sample":str(safe),"alias":"sfz"},{"op":"notes","pattern":p,"channel":"sfz","mode":"append","notes":[{"t":0,"len":240,"key":69,"vel":0.2}]}]})
            safe_rev=safe_set["project"]["revision"];assert not c.call("project_render",{"revision":safe_rev,"sample_rate":22050,"tail_seconds":0})["silent"]
            rev=c.call("undo",{"revision":safe_rev})["revision"]
            ok("authorized SFZ samples render through native scoped parser")
            check=c.call("project_validate");assert check["valid"] and check["native_render_ready"],check
            rendered=c.call("project_render",{"revision":rev,"path":"diagnostic.wav","sample_rate":48000,"tail_seconds":0.25,"include_audio_preview":True})
            assert rendered["frames"]>40000 and not rendered["silent"] and rendered["nonfinite_frames"]==0,rendered
            assert rendered["verified_preview_bytes"]>100000
            with wave.open(str(root/"diagnostic.wav"),"rb") as w:
                assert w.getnchannels()==2 and w.getsampwidth()==3 and w.getframerate()==48000 and w.getnframes()==rendered["frames"]
            c.call("project_render",{"revision":rev,"path":"diagnostic.wav","tail_seconds":0},error=True)
            c.i+=1;request={"jsonrpc":"2.0","id":c.i,"method":"tools/call","params":{"name":"headroom_project_render","arguments":{"revision":rev,"path":"cancelled.wav","tail_seconds":4}}};cancel_msg={"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":c.i,"reason":"smoke-test cancellation"}}
            c.p.stdin.write(json.dumps(request)+"\n"+json.dumps(cancel_msg)+"\n");c.p.stdin.flush();cancelled=c.responses.get(timeout=90);assert cancelled["id"]==c.i and cancelled["result"]["isError"] and not (root/"cancelled.wav").exists(),cancelled
            ok("MCP cancellation prevents publishing partial output")
            # Fill the bounded call queue, then send cancellation beyond it.
            # Replies may be out of order because queue-full errors are immediate.
            c.i+=1;rid=c.i
            request={"jsonrpc":"2.0","id":rid,"method":"tools/call","params":{"name":"headroom_project_render","arguments":{"revision":rev,"path":"queued-cancel.wav","range":[0,96000],"tail_seconds":8}}}
            burst=[request]
            for _ in range(24):
                c.i+=1;burst.append({"jsonrpc":"2.0","id":c.i,"method":"ping"})
            burst.append({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":rid,"reason":"queue overflow smoke"}})
            c.p.stdin.write("".join(json.dumps(msg)+"\n" for msg in burst));c.p.stdin.flush()
            responses={x["id"]:x for x in [c.responses.get(timeout=90) for _ in range(25)]}
            assert responses[rid]["result"]["isError"] and not (root/"queued-cancel.wav").exists(),responses[rid]
            ok("Cancellation bypasses a saturated RPC queue")
            report["render"]=rendered;ok("actual native DSP render, WAV export, audio preview and quality measurements")
            time.sleep(0.2)
            stats=idle_stats(c.p.pid)
            if stats:
                assert stats["threads"]<=2 and stats["socket_count"]==0 and stats["children"]==0,stats
                report["idle_after_render"]=stats
            saved=c.call("project_save",{"revision":rev,"path":"diagnostic.headroom"});assert not saved["dirty"]
            assert (root/"diagnostic.headroom").is_file()
            reopened=c.call("project_open",{"path":"diagnostic.headroom"});assert reopened["counts"]["notes"]==2 and reopened["counts"]["clips"]==3
            rev=reopened["revision"]
            changed=c.call("edit",{"revision":rev,"edits":[{"op":"song","name":"Changed"}]});rev=changed["project"]["revision"]
            f=root/"diagnostic.headroom";f.write_text(f.read_text()+"\n")
            old=f.read_bytes()
            c.call("project_save",{"revision":rev,"overwrite_opened":True},error=True)
            assert f.read_bytes()==old
            c.call("project_save",{"revision":rev,"path":"../escape.headroom"},error=True)
            saved=c.call("project_save",{"revision":rev,"path":"diagnostic-edited.headroom"});assert not saved["dirty"]
            ok("native .headroom reopen, atomic save-as and external conflict protection")
            if ns.keep_demo:
                out=pathlib.Path(ns.keep_demo);out.mkdir(parents=True,exist_ok=True)
                for name in ["diagnostic.headroom","diagnostic.wav"]:
                    (out/name).write_bytes((root/name).read_bytes())
                # Provide the user an independently openable synthetic diagnostic asset.
                (out/"tone.wav").write_bytes(tone.read_bytes())
                data=json.loads((out/"diagnostic.headroom").read_text())
                for channel in data["channels"]:
                    if channel.get("audio"):
                        channel["audio"]["file"]="./tone.wav"
                (out/"diagnostic.headroom").write_text(json.dumps(data,separators=(",",":")))
            c.call("project_close")
            # Measure a large hypothetical diagnostic note list without rendering it.
            big=c.call("project_create",{"name":"Stress-test project"});initial=big["initial_pattern_id"];start=time.perf_counter()
            edited_big=c.call("edit",{"revision":big["revision"],"edits":[{"op":"add_channel","name":"Diagnostic","kind":"wave","alias":"diagnostic"},{"op":"notes","pattern":initial,"channel":"diagnostic","mode":"replace","notes":[{"t":i*240,"len":120,"key":69,"vel":0.2} for i in range(20000)]}]})
            report["large_edit_20000_notes_ms"]=(time.perf_counter()-start)*1000
            assert edited_big["project"]["counts"]["notes"]==20000
            lookup=c.call("project_inspect",{"section":"notes","id":initial,"channel":edited_big["aliases"]["diagnostic"],"offset":19999,"limit":1});assert lookup["total"]==20000 and lookup["items"][0]["index"]==19999
            c.call("project_close",{"discard_unsaved":True});ok("large 20,000-note transaction and bounded pagination")
        finally:
            c.close()
        ok("client EOF terminates process cleanly")
        for v in ("2024-11-05","2025-03-26","2025-06-18"):
            old=Client(exe,root,lib,v)
            try:
                assert old.call("info")["transport"]=="stdio"
            finally:
                old.close()
        ok("legacy MCP negotiation and compatible text/structured results")
    report["passed"]=cases;print(json.dumps(report,indent=2),flush=True)
    if ns.report:
        pathlib.Path(ns.report).write_text(json.dumps(report,indent=2))
if __name__=="__main__":
    main()
