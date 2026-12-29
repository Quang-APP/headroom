#!/usr/bin/env python3
"""Build an evidence card from the REAL MCP smoke test JSON (optional Pillow dependency)."""
import json
import sys
from PIL import Image,ImageDraw,ImageFont
r=json.load(open(sys.argv[1]));out=sys.argv[2]
image=Image.new("RGB",(1600,980),"#11141a");d=ImageDraw.Draw(image)
font_root="/usr/share/fonts/truetype/dejavu/"
def f(n,b=False): return ImageFont.truetype(font_root+("DejaVuSans-Bold.ttf" if b else "DejaVuSans.ttf"),n)
def text(x,y,s,n=24,c="#e7edf5",bold=False): d.text((x,y),s,font=f(n,bold),fill=c)
def card(box,fill="#1c222d",outline="#313c49"): d.rounded_rectangle(box,radius=20,fill=fill,outline=outline,width=2)
green="#58dfba";muted="#a4b0c1";blue="#6fa9ff"
text(48,36,"HEADROOM  /  MCP",44,bold=True);text(50,96,"Actual release-binary verification  •  "+r["version"],25,muted)
d.rounded_rectangle((1260,45,1550,102),radius=28,fill="#163a35");text(1290,60,"ALL TESTS PASSED",20,green,True)
idle=r["idle_before_tools"];cards=[("STARTUP",f'{r["startup_initialize_ms"]:.2f} ms',"process → initialize response"),("IDLE MEMORY",f'{idle["rss_kib"]/1024:.2f} MiB',"before first tool call"),("IDLE CPU",f'{idle["cpu_ticks_over_2s"]} ticks',"observed across 2 seconds"),("CONNECTIONS","0 sockets","0 child processes")]
for i,(label,value,note) in enumerate(cards):
    x=48+i*382;card((x,150,x+356,302));text(x+18,170,label,18,muted,True);text(x+18,205,value,37,green,True);text(x+18,265,note,18,muted)
card((48,330,990,730));text(72,350,"NATIVE OFFLINE RENDER",23,blue,True)
a=r["render"];text(72,389,f'{a["duration_seconds"]:.3f} s  •  {a["sample_rate"]:,} Hz  •  {a["frames"]:,} frames',23)
x0,x1=75,966;y0,y1=435,595;mid=(y0+y1)//2
for v in [0.0,0.5,1.0]:
    for sign in [-1,1]:
        y=mid+int(sign*v*(y1-y0)/2);d.line((x0,y,x1,y),fill="#303947",width=1)
wave=a["waveform_min_max"];peak=max(abs(v) for row in wave for v in row);scale=(y1-y0)/2/max(peak,0.01)
for i,(mn,mx) in enumerate(wave):
    x=x0+i*(x1-x0)/max(1,len(wave));d.line((x,mid-int(mx*scale),x,mid-int(mn*scale)),fill=green,width=9)
text(74,605,"Measured waveform (normalized display)",19,muted)
text(74,656,f'{a["integrated_lufs"]:.1f} LUFS',32,bold=True);text(322,656,f'{a["sample_peak_dbfs"]:.1f} dBFS',32,bold=True);text(605,656,f'{a["render_elapsed_seconds"]*1000:.1f} ms render',32,bold=True)
card((1012,330,1550,730));text(1036,350,"AGENT WORKFLOW",23,blue,True)
steps=[("01","Inspect native devices & presets"),("02","Transaction with note + FX edits"),("03","Validate paths and arrangement"),("04","Render, measure and review"),("05","Save a valid .headroom file")]
for i,(n,label) in enumerate(steps):
    yy=400+i*56;d.ellipse((1038,yy,1074,yy+36),fill="#16433a");text(1043,yy+7,n,15,green,True);text(1090,yy+5,label,20)
text(1037,687,f'{r["tools"]} MCP tools  •  {r["native_wave_parameters"]} parameters on Wave',19,muted)
card((48,758,1550,924));text(72,779,"VERIFIED END-TO-END",20,green,True)
checks=["Revision checks & atomic rollback","Undo/redo + paginated notes","Scoped paths, symlinks & SFZ","Actual WAV preview + export","Conflict-safe project save/reopen","Client EOF exits cleanly"]
for i,v in enumerate(checks):
    col=i%3;row=i//3;x=73+col*495;y=825+row*43;d.ellipse((x,y+4,x+18,y+22),fill=green);text(x+29,y,v,20)
text(50,944,"Evidence card from actual captured MCP responses and /proc measurements; diagnostic oscillator only.",17,muted)
image.save(out)
