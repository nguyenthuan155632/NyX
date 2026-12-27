"""Pictures of the new font beside the original: preview.py NAME WEIGHT SIZE COMPARE(0/1) LINE..."""
import sys
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont, features
HERE=Path(__file__).parent
def face(file,size,w):
    f=ImageFont.truetype(str(HERE/file),size,layout_engine=ImageFont.Layout.RAQM if features.check('raqm') else ImageFont.Layout.BASIC); f.set_variation_by_axes([w]); return f
def sheet(name,rows,width=None,zoom=1):
    """rows: [(file,weight,size,text)]"""
    ims=[]
    for file,w,s,t in rows:
        f=face(file,s,w); n=int(f.getlength(t))+2*s//3+20; im=Image.new('L',(n,int(s*1.5)),255)
        ImageDraw.Draw(im).text((10,int(s*1.18)),t,font=f,fill=20,anchor='ls')
        ims.append(im.resize((im.width*zoom,im.height*zoom),0))
    W=max(i.width for i in ims); out=Image.new('L',(W,sum(i.height for i in ims)),255); y=0
    for i in ims: out.paste(i,(0,y)); y+=i.height
    p=HERE/'previews'/f'{name}.png'; out.save(p); print(p,out.size)
if __name__=='__main__':
    n,w,s,c,*L=sys.argv[1:]
    rows=[]
    for t in L:
        for ww in w.split(','):
            rows.append(('figtree.ttf',int(ww),int(s),t))
            if c=='1': rows.append(('figtree-original.ttf',int(ww),int(s),t))
    sheet(n,rows)
