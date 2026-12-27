import io, unicodedata, sys
from pathlib import Path
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont as inst
import uharfbuzz as hb
H=Path(__file__).parent; NEW=Path(sys.argv[1]) if len(sys.argv)>1 else H/'figtree.ttf'; OLD=H/'figtree-original.ttf'
o,n=TTFont(OLD),TTFont(NEW)
V='aăâeêioôơuưy'; T=['','\u0300','\u0301','\u0309','\u0303','\u0323']; N=lambda s:unicodedata.normalize('NFC',s)
letters=[N(v+t) for v in V for t in T]+['đ']; letters+=[c.upper() for c in letters]
need={ord(c) for c in letters}|set(range(0x1EA0,0x1EFA))|{0x300,0x301,0x302,0x303,0x306,0x309,0x31B,0x323,0x20AB}
cm=n.getBestCmap(); assert not need-set(cm), [hex(c) for c in need-set(cm)]
assert all(cm[k]==v for k,v in o.getBestCmap().items())
print('cmap ok:',len(need),'needed; the original lacked',len(need-set(o.getBestCmap())), '; accented letters', len([c for c in letters if ord(c)>127]))
fv=lambda f:([(a.axisTag,a.minValue,a.defaultValue,a.maxValue) for a in f['fvar'].axes],[(f['name'].getDebugName(i.subfamilyNameID),i.coordinates) for i in f['fvar'].instances],f['avar'].segments)
assert fv(o)==fv(n); print('axes, instances, avar the same:',fv(n)[0],[i[0] for i in fv(n)[1]])
for w in (300,400,500,600,700,900):
    a,b=inst(TTFont(OLD),{'wght':w}),inst(TTFont(NEW),{'wght':w})
    for g in o.getGlyphOrder():
        assert a['hmtx'][g]==b['hmtx'][g],(w,g); x,y=a['glyf'][g],b['glyf'][g]
        assert x.getCoordinates(a['glyf'])[:2]==y.getCoordinates(b['glyf'])[:2] and x.isComposite()==y.isComposite(),(w,g)
print('old outlines and advances unchanged at 300 400 500 600 700 900')
for t,ks in (('hhea',('ascent','descent','lineGap')),('OS/2',('sTypoAscender','sTypoDescender','sTypoLineGap','usWinAscent','usWinDescent','sxHeight','sCapHeight'))):
    for k in ks: assert getattr(o[t],k)==getattr(n[t],k)
print('vertical metrics unchanged; family',n['name'].getDebugName(16))
buf=io.BytesIO(); n.save(buf); TTFont(io.BytesIO(buf.getvalue())); print('save and reload ok',len(buf.getvalue()),'bytes; was',OLD.stat().st_size)
def shape(p,w,s,features=None):
    f=hb.Font(hb.Face(hb.Blob.from_file_path(str(p)))); f.set_variations({'wght':w}); b=hb.Buffer(); b.add_str(s); b.guess_segment_properties(); hb.shape(f,b,features or {})
    return [(f.glyph_to_string(i.codepoint),q.x_advance,q.x_offset,q.y_offset) for i,q in zip(b.glyph_infos,b.glyph_positions)]
text='Đường xưa mây trắng, những người thợ sửa lỗi lúc nửa đêm '+' '.join(letters)
for w in (300,400,600,700,900):
    c,d=shape(NEW,w,text),shape(NEW,w,unicodedata.normalize('NFD',text)); assert c==d,w; assert not any(g[0]=='.notdef' for g in c)
    ascii_='The quick brown fox jumps over AVATAR Tokyo. Ça été ô, naïve façade "Yes" 1,234'
    assert shape(OLD,w,ascii_)==shape(NEW,w,ascii_)
print('NFD shapes the same as NFC; other text shapes as before')
print('hook on m, dot below n:',shape(NEW,400,'m\u0309'),shape(NEW,400,'n\u0323'),shape(NEW,400,'n\u0309'))
for p in ('To','Tơ','Tộ','Vạ','vơ','ơi','ưa','ươ','ộ,'): print(p,shape(NEW,400,p),end='  ')
print()
for w in (300,400,500,600,700,900):
    b=inst(TTFont(NEW),{'wght':w}); gl=b['glyf']
    ext=[]
    for c in letters:
        g=gl[cm[ord(c)]]; g.recalcBounds(gl); ext.append((g.yMax,g.yMin,c))
    print(w,'highest',sorted(ext,reverse=True)[:3],'lowest',min((e[1],e[2]) for e in ext), 'highest small', max(e for e in ext if e[2].islower()))
