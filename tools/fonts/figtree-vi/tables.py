# cmap, kerning, mark positions, metrics.

extra = {0x309: "uni0309", 0x323: "uni0323", 0x31B: "uni031B", 0x20AB: "dong"}
for t in font["cmap"].tables:
    if t.isUnicode():
        t.cmap.update({c: v[0] for c, v in new_letters.items()})
        t.cmap.update(extra)

gpos, gsub = font["GPOS"].table, font["GSUB"].table
by_near = {}
for name, near, horned in new_letters.values():
    by_near.setdefault(near, []).append((name, horned))
gid = font.getGlyphID


def in_order(coverage, *parallel):
    rows = sorted(zip(coverage.glyphs, *parallel), key=lambda r: gid(r[0]))
    coverage.glyphs = [r[0] for r in rows]
    return [[r[i + 1] for r in rows] for i in range(len(parallel))]


# Kerning is that of the letter without the new parts. After a horn there is none: the horn fills the gap.
for lookup in gpos.LookupList.Lookup:
    if lookup.LookupType != 2:
        continue
    for st in lookup.SubTable:
        if st.Format == 1:
            for ps in st.PairSet:
                for r in list(ps.PairValueRecord):
                    for name, _ in by_near.get(r.SecondGlyph, ()):
                        r2 = copy.deepcopy(r)
                        r2.SecondGlyph = name
                        ps.PairValueRecord.append(r2)
                ps.PairValueRecord.sort(key=lambda r: gid(r.SecondGlyph))
                ps.PairValueCount = len(ps.PairValueRecord)
            for g, ps in list(zip(st.Coverage.glyphs, st.PairSet)):
                for name, horned in by_near.get(g, ()):
                    if not horned:
                        st.Coverage.glyphs.append(name)
                        st.PairSet.append(copy.deepcopy(ps))
            st.PairSet, = in_order(st.Coverage, st.PairSet)
            st.PairSetCount = len(st.PairSet)
        else:
            for g in list(st.Coverage.glyphs):
                for name, horned in by_near.get(g, ()):
                    if not horned:
                        st.Coverage.glyphs.append(name)
                        if g in st.ClassDef1.classDefs:
                            st.ClassDef1.classDefs[name] = st.ClassDef1.classDefs[g]
            in_order(st.Coverage)
            for g, c in list(st.ClassDef2.classDefs.items()):
                for name, _ in by_near.get(g, ()):
                    st.ClassDef2.classDefs[name] = c

# Loose marks: the hook goes where the breve goes, the dot below where the comma below goes.
for lookup in gpos.LookupList.Lookup:
    for st in lookup.SubTable:
        if lookup.LookupType == 4:
            cov, arr = st.MarkCoverage, st.MarkArray
        elif lookup.LookupType == 6:
            cov, arr = st.Mark1Coverage, st.Mark1Array
        else:
            continue
        for like, name, x in (("uni0306", "uni0309", None), ("uni0326", "uni0323", 40)):
            if like in cov.glyphs:
                rec = copy.deepcopy(arr.MarkRecord[cov.glyphs.index(like)])
                if x is not None:   # half the dot, at every weight
                    dot_like = next(s for l in gpos.LookupList.Lookup for s in l.SubTable
                                    if l.LookupType == 4 and "uni0307" in s.MarkCoverage.glyphs)
                    src = dot_like.MarkArray.MarkRecord[dot_like.MarkCoverage.glyphs.index("uni0307")].MarkAnchor
                    y = rec.MarkAnchor.YCoordinate
                    rec.MarkAnchor = copy.deepcopy(src)
                    rec.MarkAnchor.YCoordinate = y
                    if getattr(rec.MarkAnchor, "YDeviceTable", None):
                        rec.MarkAnchor.YDeviceTable = None
                cov.glyphs.append(name)
                arr.MarkRecord.append(rec)
                arr.MarkCount = len(arr.MarkRecord)

# The i loses its dot under a loose hook too, and keeps it over a loose dot below.
for lookup in gsub.LookupList.Lookup:
    for st in lookup.SubTable:
        for cov in getattr(st, "LookAheadCoverage", None) or []:
            for like, name in (("acutecomb", "uni0309"), ("uni0326", "uni0323")):
                if like in cov.glyphs and name not in cov.glyphs:
                    cov.glyphs.append(name)
            in_order(cov)

vertical = {t: {k: getattr(font[t], k) for k in keys} for t, keys in {
    "hhea": ("ascent", "descent", "lineGap"),
    "OS/2": ("sTypoAscender", "sTypoDescender", "sTypoLineGap", "usWinAscent", "usWinDescent")}.items()}

os2 = font["OS/2"]
os2.setUnicodeRanges(os2.getUnicodeRanges() | {6, 29, 33})   # loose marks, Vietnamese letters, currency
if hasattr(os2, "ulCodePageRange1"):
    os2.ulCodePageRange1 |= 1 << 8                              # Vietnamese
for r in font["name"].names:
    if r.nameID == 5:
        r.string = r.toUnicode() + "; Vietnamese letters added"

del font["HVAR"]
add_HVAR(font)
