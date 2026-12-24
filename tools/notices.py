"""Writes docs/libraries.txt and vendor/projectM-NOTICES.txt: every library in
Vela on any system, with its license. Run it when a dependency changes, after
cargo fetch and tools/build-milkdrop.ps1."""
import pathlib,re,subprocess
R=pathlib.Path(__file__).resolve().parent.parent; M=R/'target/milk/libprojectM-4.1.8'
def rd(p): return p.read_text(encoding='utf8',errors='replace').strip()
def head(p):
    t=rd(p); return t
line='\n\n'+'='*72+'\n'
soil=re.search(r'/\*.*?\*/',rd(M/'vendor/SOIL2/SOIL2.c'),re.S); dxt=re.search(r'/\*.*?\*/',rd(M/'vendor/SOIL2/image_DXT.c'),re.S)
stb=rd(M/'vendor/SOIL2/stb_image.h')[-2600:]; stb=stb[stb.find('This software is available'):] if 'This software is available' in stb else 'stb_image and stb_image_write by Sean Barrett: public domain.'
out='projectM-4.dll, libprojectM-4.dylib and libprojectM-4.so are projectM 4.1.8 (LGPL 2.1,\nsee projectM-LICENSE.txt), changed and built by tools/build-milkdrop.ps1 and\npackaging/milkdrop.sh. The scripts hold every change and download the original\nsource from github.com/projectM-visualizer/projectm. You may replace the file with\nyour own build. It has these libraries inside, GLEW on Windows only:'
for n,t in [('GLEW 2.2.0',rd(R/'target/milk/glew-2.2.0/LICENSE.txt')),('projectm-eval',rd(M/'vendor/projectm-eval/LICENSE.md')),('hlslparser',rd(M/'vendor/hlslparser/LICENSE')),('SOIL2',(soil.group(0) if soil else '')+'\n\n'+(dxt.group(0) if dxt else '')+'\n\n'+stb.replace('*/','').strip()),('GLM','Copyright (c) 2005 G-Truc Creation. Used under the MIT License:\n\n'+rd(M/'vendor/hlslparser/LICENSE').split('\n\n',2)[2])]: out+=line+n+'\n'+line.strip('\n')+'\n\n'+t
(R/'vendor/projectM-NOTICES.txt').write_text(out+'\n',encoding='utf8',newline='\n')
tree=subprocess.run(['cargo','tree','--offline','--target','all','-e','normal','--prefix','none','-f','{p}|{l}|{r}'],cwd=R,capture_output=True,text=True).stdout
reg=next(pathlib.Path.home().glob('.cargo/registry/src/*')); seen={}; texts={}; none=[]
for l in tree.splitlines():
    l=l.replace(' (*)','').replace(' (proc-macro)',''); p,lic,rep=(l.split('|')+['',''])[:3]; name,ver=p.split()[:2]
    if name=='vela' or (name,ver) in seen: continue
    seen[(name,ver)]=(lic,rep); own=R/'vendor'/name; d=own if own.is_dir() else reg/f'{name}-{ver[1:]}'
    fs=[f for f in d.glob('*') if f.is_file() and re.match(r'(?i)(licen[sc]e|copying|notice|copyright|unlicense)',f.name)]
    if not fs: none.append(name)
    for f in fs: texts.setdefault(re.sub(r'\s+',' ',rd(f)),(rd(f),[]))[1].append(name)
o='Vela is built with these Rust libraries. Their license texts follow the list.\nThe source of each one is at the address beside it.\n\n'+'\n'.join(f'{n} {v[1:]}  {a}  {b}' for (n,v),(a,b) in sorted(seen.items()))
for t,names in sorted(texts.values(),key=lambda x:x[1][0]): o+=line+', '.join(sorted(set(names)))+'\n'+line.strip('\n')+'\n\n'+t
o+=line+'Packages that come without a license text'+'\n'+line.strip('\n')+'\n\negui and its parts (eframe, epaint, emath, ecolor, egui-winit, egui_glow, egui_extras):\nCopyright (c) 2018 Emil Ernerfeldt and contributors, MIT or Apache 2.0.\nSymphonia: Copyright (c) 2019 the Project Symphonia Developers, Mozilla Public\nLicense 2.0, https://www.mozilla.org/MPL/2.0/. Used unchanged; the source is at the\naddress above.\nThe others keep the license named in the list, by the authors at the address there:\n'+', '.join(none)
(R/'docs/libraries.txt').write_text(o+'\n',encoding='utf8',newline='\n')
print(len(seen),'libraries',len(texts),'texts',len(o)//1024,'KB; no text in package:',none)
