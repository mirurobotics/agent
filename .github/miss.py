import json,sys,os,collections
d=json.load(open(sys.argv[1]))["data"][0]
R=collections.defaultdict(dict)
for f in d["functions"]:
    for r in f["regions"]:
        if r[7]!=0: continue
        p=f["filenames"][r[5]]; k=tuple(r[:4]); R[p][k]=R[p].get(k,0)+r[4]
mods=collections.defaultdict(lambda:[0,0])
for f in d["files"]:
    s=f["summary"]["regions"]; m=mods[os.path.dirname(f["filename"])]; m[0]+=s["covered"]; m[1]+=s["count"]
cwd=os.getcwd()+"/"
for m,(c,n) in sorted(mods.items(),key=lambda x:x[1][0]/max(1,x[1][1])): print("MOD %.2f %d/%d %s"%(100*c/max(1,n),c,n,m.replace(cwd,"")))
for p in sorted(R):
    z=sorted(k for k,v in R[p].items() if v==0)
    if z: print("MISS",p.replace(cwd,""),len(z)," ".join("%d:%d-%d:%d"%k for k in z))
