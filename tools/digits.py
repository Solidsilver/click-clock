"""Makes pkg/fonts/ClickClockDigits-*.ttf: the digits of Archivo, wide and all of the same width. Needs fonttools, and as
archivo.ttf in this folder Archivo[wdth,wght].ttf from https://github.com/google/fonts/tree/main/ofl/archivo."""
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont
from fontTools import subset
for w,style in ((500,"Medium"),(600,"SemiBold")):
    f=instantiateVariableFont(TTFont("archivo.ttf"),{"wdth":125,"wght":w})
    o=subset.Options();o.layout_features=["kern","tnum"];o.name_IDs=["*"];o.notdef_outline=True
    s=subset.Subsetter(o);s.populate(text="0123456789:. dhmins\u00a0\u2009");s.subset(f)
    g=f["GSUB"].table;m={}
    for r in g.FeatureList.FeatureRecord:
        if r.FeatureTag=="tnum":
            for i in r.Feature.LookupListIndex:
                for st in g.LookupList.Lookup[i].SubTable: m.update(getattr(st,"ExtSubTable",st).mapping)
    for t in f["cmap"].tables: t.cmap={k:m.get(v,v) for k,v in t.cmap.items()}
    del f["GSUB"]
    n=f["name"];n.names=[x for x in n.names if x.nameID in (0,5,13,14)]
    for i,t in ((1,"Click Clock Digits "+style),(2,"Regular"),(3,"ClickClockDigits-"+style),(4,"Click Clock Digits "+style),(6,"ClickClockDigits-"+style),(16,"Click Clock Digits"),(17,style)): n.setName(t,i,3,1,0x409)
    f["OS/2"].usWeightClass=w; f["OS/2"].usWidthClass=5
    for t in("STAT","fvar"): 
        if t in f: del f[t]
    f.save(f"../pkg/fonts/ClickClockDigits-{style}.ttf")
    h=f["hmtx"];c=f.getBestCmap();print(style,[h[c[ord(d)]][0] for d in "0123456789:"], "GSUB" in f)
