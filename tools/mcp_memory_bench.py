#!/usr/bin/env python3
"""Headroom actual stdio benchmark, original isolated diagnostic tones only."""
import argparse, pathlib, subprocess, queue, threading, time, json, math, wave, struct, sys, hashlib
from array import array
from collections import defaultdict
class Client:
 def __init__(self,exe,root,max_secs=120):
  self.p=subprocess.Popen([str(exe),"--root",str(root),"--max-render-seconds",str(max_secs)],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,bufsize=1)
  self.q=queue.Queue();self.i=0;self.errors=[]
  def read():
   try:
    for l in self.p.stdout:self.q.put(json.loads(l))
   except BaseException as e:self.q.put(e)
  threading.Thread(target=read,daemon=True).start()
  threading.Thread(target=lambda:self.errors.extend(self.p.stderr),daemon=True).start()
  self.request("initialize",{"protocolVersion":"2025-11-25","clientInfo":{"name":"rss-bench","version":"1"},"capabilities":{}})
  self.p.stdin.write(json.dumps({"jsonrpc":"2.0","method":"notifications/initialized"})+"\n");self.p.stdin.flush()
 def request(self,method,args):
  self.i+=1;self.p.stdin.write(json.dumps({"jsonrpc":"2.0","id":self.i,"method":method,"params":args})+"\n");self.p.stdin.flush()
  r=self.q.get(timeout=180)
  if isinstance(r,BaseException):raise r
  assert r["id"]==self.i,r
  return r["result"]
 def call(self,name,args={}):
  r=self.request("tools/call",{"name":"headroom_"+name,"arguments":args})
  if r.get("isError"): raise RuntimeError(r["content"][0]["text"])
  v=r.get("structuredContent") or json.loads(r["content"][0]["text"])
  for content in r["content"]:
   if content.get("type")=="audio":v["audio_preview_base64"]=content["data"]
  return v
 def close(self):
  self.p.stdin.close();c=self.p.wait(timeout=10);assert c==0,(c,self.errors)
def rss(pid):
 try:
  lines=pathlib.Path(f"/proc/{pid}/status").read_text().splitlines()
  d={i.split(":")[0]:i.split(":")[1].strip().split()[0] for i in lines if ":" in i and i.split(":")[0] in ["VmRSS","VmHWM","RssAnon","RssFile","Threads","VmSize"]}
  return {k:int(v) for k,v in d.items()}
 except (FileNotFoundError,ProcessLookupError):return {}
def children(pid):
 try:return [int(i) for i in pathlib.Path(f"/proc/{pid}/task/{pid}/children").read_text().split()]
 except (OSError,ValueError):return []
def make_tone(path,seconds,rate=48000,mono=False,freq=440,width=2):
 if path.exists():return
 ch=1 if mono else 2
 typ='h' if width==2 else 'i'; amp=2000 if width==2 else 150000000
 # One second of two unrelated low-level sine tones, repeated as a diagnostic signal.
 a=array(typ)
 for i in range(rate):
  a.append(int(amp*math.sin(2*math.pi*freq*i/rate)))
  if ch==2:a.append(int(amp*math.sin(2*math.pi*(freq+11)*i/rate)))
 if sys.byteorder!='little':a.byteswap()
 b=a.tobytes()
 with wave.open(str(path),"wb") as w:
  w.setnchannels(ch);w.setsampwidth(width);w.setframerate(rate)
  for _ in range(seconds):w.writeframesraw(b)
def sf2_fixture(path,megabytes=64):
 if path.exists():return
 # Minimal RIFF SoundFont container with two preset headers (last sentinel);
 # sparse silence sample pool, metadata-only listing, not a musical asset.
 def chunk(k,b):return k+struct.pack("<I",len(b))+b+(b"\0" if len(b)%2 else b"")
 phdr=(b"Diagnostic".ljust(20,b"\0")+struct.pack("<HHHIII",0,0,0,0,0,0)+b"EOP".ljust(20,b"\0")+struct.pack("<HHHIII",0,0,0,0,0,0))
 pd=b"pdta"+chunk(b"phdr",phdr)+b"".join(chunk(k,b"") for k in [b"pbag",b"pgen",b"inst",b"ibag",b"igen",b"shdr"])
 size=megabytes*1024*1024
 with path.open("wb") as f:
  f.write(b"RIFF"+struct.pack("<I",4+8+4+8+size+8+len(pd))+b"sfbk")
  f.write(b"LIST"+struct.pack("<I",4+8+size)+b"sdta"+b"smpl"+struct.pack("<I",size))
  f.seek(size-1,1);f.write(b"\0");f.write(b"LIST"+struct.pack("<I",len(pd))+pd)
def main():
 ap=argparse.ArgumentParser();ap.add_argument("binary");ap.add_argument("root");ap.add_argument("--report",required=True);ap.add_argument("--stress",action="store_true");args=ap.parse_args()
 root=pathlib.Path(args.root).resolve(); root.mkdir(parents=True,exist_ok=True)
 for i in range(4):make_tone(root/f"clip{i}.wav",30,48000,freq=180+i*31)
 make_tone(root/"long.wav",120,96000,freq=220,width=4)
 sf2_fixture(root/"large.sf2",96)
 if args.stress:make_tone(root/"mono.wav",120,96000,True,330,4)
 report=[];c=Client(args.binary,root)
 def mark(label,data=None):
  r=rss(c.p.pid); row={"stage":label,**r,"children":children(c.p.pid)}
  if data is not None:row["data"]=data
  report.append(row);print(json.dumps(row),flush=True)
 def task(label,fn):
  peaks=defaultdict(int);done=threading.Event()
  def sample():
   while not done.is_set():
    current=rss(c.p.pid)
    for k,v in current.items():peaks[k]=max(v,peaks[k])
    for child in children(c.p.pid):
     cr=rss(child);peaks["child_RSS"]=max(cr.get("VmRSS",0),peaks["child_RSS"])
    time.sleep(.005)
  t=threading.Thread(target=sample);t.start();begin=time.monotonic()
  try:r=fn()
  finally:done.set();t.join()
  time.sleep(.1)
  info={k:r[k] for k in ["frames","duration_seconds","integrated_lufs","sample_peak_dbfs","rms_dbfs","channels","over_full_scale_frames","stereo_correlation","waveform_min_max"] if k in r}
  mark(label,{"peak":dict(peaks),"elapsed_s":round(time.monotonic()-begin,3),"metrics":info})
  return r
 try:
  time.sleep(.3);mark("initialize")
  for i in range(4):task(f"inspect clip {i}",lambda i=i:c.call("asset_inspect",{"path":f"clip{i}.wav"}))
  for i in range(2):task(f"inspect 120s 96k stereo {i}",lambda:c.call("asset_inspect",{"path":"long.wav"}))
  if args.stress:task("inspect long mono",lambda:c.call("asset_inspect",{"path":"mono.wav"}))
  task("list 96MiB soundfont",lambda:c.call("asset_inspect",{"path":"large.sf2"}))
  p=c.call("project_create",{"name":"Diagnostic sequence","tempo":120});rev=p["revision"]
  # Source assets edited and arranged serially with natural 30-second lengths.
  edits=[]
  for i in range(4):
   edits += [{"op":"import_audio","path":f"clip{i}.wav","name":f"Tone {i}","alias":f"audio{i}"},{"op":"place_clip","kind":"audio","source":f"audio{i}","t":i*30*1920,"lane":i}]
  p=task("edit import 4 assets",lambda:c.call("edit",{"revision":rev,"edits":edits}));rev=p["project"]["revision"]
  for i in range(2):
   task(f"render 90s 48k {i}",lambda:c.call("project_render",{"revision":rev,"sample_rate":48000,"tail_seconds":0,"range":[0,90*1920]}))
  task("render 120s 96k",lambda:c.call("project_render",{"revision":rev,"sample_rate":96000,"tail_seconds":0,"range":[0,120*1920]}))
  time.sleep(1);mark("idle after render")
  c.call("project_close",{"discard_unsaved":True});time.sleep(.5);mark("idle after close")
  p=c.call("project_create",{"name":"Long diagnostic tone","tempo":120});rev=p["revision"]
  p=task("import long stereo",lambda:c.call("edit",{"revision":rev,"edits":[{"op":"import_audio","path":"long.wav","name":"Long tone","alias":"long"},{"op":"place_clip","kind":"audio","source":"long","t":0,"lane":0}]}));rev=p["project"]["revision"]
  for i in range(2):
   task(f"render long source 120s 96k {i}",lambda:c.call("project_render",{"revision":rev,"sample_rate":96000,"tail_seconds":0,"range":[0,120*1920]}))
  # Exact parity check: same audio/native render, analysis-only vs export.
  req={"revision":rev,"sample_rate":48000,"tail_seconds":0,"range":[0,4*1920],"include_audio_preview":True}
  a=task("analyze 4s",lambda:c.call("project_render",req))
  export=root/f"fixture-export-{time.time_ns()}.wav"
  try:
   b=task("export 4s",lambda:c.call("project_render",{**req,"path":export.name,"format":"wav24"}))
   fields=("frames","integrated_lufs","sample_peak_dbfs","rms_dbfs","stereo_correlation","waveform_min_max","audio_preview_base64")
   assert all(a[k]==b[k] for k in fields),"analysis/export mismatch"
   mark("exact native WAV/preview parity",{"wav_sha256":hashlib.sha256(export.read_bytes()).hexdigest(),"preview_sha256":hashlib.sha256(a["audio_preview_base64"].encode()).hexdigest()})
  finally:export.unlink(missing_ok=True)
  c.call("project_close",{"discard_unsaved":True});time.sleep(.5);mark("idle after long project")
 finally:
  c.close();assert not pathlib.Path(f"/proc/{c.p.pid}").exists()
  pathlib.Path(args.report).write_text(json.dumps(report,indent=2))
if __name__=="__main__":main()
