"""The preview sheets. Each line: the new font, then the same line in the original."""
import unicodedata
from preview import sheet, HERE
N=lambda s:unicodedata.normalize('NFC',s); T=['','\u0300','\u0301','\u0309','\u0303','\u0323']
L=['Font chữ Claude Code song ngữ','Đường xưa mây trắng, những người thợ sửa lỗi lúc nửa đêm','ươ ưa ơi ướt người thưởng NGƯỜI ƯỚT ĐƯỜNG']
row=lambda vs:' '.join(''.join(N(v+t) for t in T) for v in vs)
A=[row('aăâ')+' đ',row('eêio'),row('ôơuưy')+' ₫']; A+=[a.upper() for a in A]
new,old='figtree.ttf','figtree-original.ttf'
for w in (400,500,600,700):
    for s,z in ((16,2),(24,2),(96,1)):
        sheet(f'text-{w}-{s}px',[(f,w,s,t) for t in L for f in (new,old)],zoom=z)
        sheet(f'alphabet-{w}-{s}px',[(f,w,s,t) for t in A for f in (new,old)],zoom=z)
sheet('neighbours-96px',[(new,w,96,t) for w in (400,500,600,700) for t in ('oơo uưu nơn oộo aấa eểe yỵy','OƠO UƯU HƠH OỘO AẤA EỂE')])
for p in ('Font chữ Claude Code song ngữ','Người dùng sửa lỗi ở đường dẫn'): pass
sheet('phone-42px',[(new,w,42,t) for w in (400,500,600) for t in ('Font chữ Claude Code song ngữ','Người dùng nhờ sửa lỗi, thử lại những bước đã hỏng','ư, ơ đã thon hơn chưa? Để ý chữ “thưởng”, “rượu”, “ngữ”')])
