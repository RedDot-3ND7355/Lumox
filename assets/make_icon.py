import math, sys
from PIL import Image, ImageDraw, ImageFilter, ImageChops
S=1024
CY=(34,211,238); VI=(139,92,246); PK=(236,72,153)
def lerp(a,b,t): return tuple(int(a[i]+(b[i]-a[i])*t) for i in range(3))
def grad(t,stops=(CY,VI,PK,CY)):
    t=max(0,min(1,t))*(len(stops)-1); i=min(int(t),len(stops)-2); return lerp(stops[i],stops[i+1],t-i)
def rr_mask(box,r,scale=1):
    m=Image.new('L',(S,S),0); ImageDraw.Draw(m).rounded_rectangle(box,r,fill=255); return m
img=Image.new('RGBA',(S,S),(0,0,0,0))
pad=40; box=(pad,pad,S-pad,S-pad); R=230
# body
body=Image.new('RGBA',(S,S),(11,10,18,255))
# subtle inner violet haze
haze=Image.new('RGBA',(S,S),(0,0,0,0)); hd=ImageDraw.Draw(haze)
hd.ellipse((180,160,840,820),fill=(109,40,217,90)); haze=haze.filter(ImageFilter.GaussianBlur(140))
body=Image.alpha_composite(body,haze)
mask=rr_mask(box,R)
img.paste(body,(0,0),mask)
# conic rim
conic=Image.new('RGB',(S,S)); px=conic.load(); c=S/2
for y in range(S):
    for x in range(S):
        a=(math.atan2(x-c,-(y-c))/(2*math.pi))%1.0
        px[x,y]=grad(a)
rim=rr_mask(box,R); inner=rr_mask((pad+14,pad+14,S-pad-14,S-pad-14),R-14)
rimm=ImageChops.subtract(rim,inner)
rimimg=Image.new('RGBA',(S,S),(0,0,0,0)); rimimg.paste(conic,(0,0),rimm)
glow=rimimg.filter(ImageFilter.GaussianBlur(18))
gm=glow.split()[3].point(lambda v:int(v*0.8)); glow.putalpha(ImageChops.multiply(gm,mask))
img=Image.alpha_composite(img,glow); img=Image.alpha_composite(img,rimimg)
# L
lm=Image.new('L',(S,S),0); d=ImageDraw.Draw(lm); w=110
x0,y0,y1,x1=355,250,745,690
d.line([(x0,y0),(x0,y1)],fill=255,width=w); d.line([(x0,y1),(x1,y1)],fill=255,width=w)
for p in [(x0,y0),(x0,y1),(x1,y1)]: d.ellipse((p[0]-w/2,p[1]-w/2,p[0]+w/2,p[1]+w/2),fill=255)
lin=Image.new('RGB',(S,S)); lp=lin.load()
for y in range(S):
    for x in range(S):
        lp[x,y]=grad(((x-x0)+(y-y0))/((x1-x0)+(y1-y0)+120),(CY,VI,PK))
Limg=Image.new('RGBA',(S,S),(0,0,0,0)); Limg.paste(lin,(0,0),lm)
lg=Limg.filter(ImageFilter.GaussianBlur(40)); a=lg.split()[3].point(lambda v:min(255,int(v*1.3))); lg.putalpha(a)
img=Image.alpha_composite(img,lg); img=Image.alpha_composite(img,Limg)
# white-hot core
core=Image.new('L',(S,S),0); dc=ImageDraw.Draw(core); cw=34
dc.line([(x0,y0),(x0,y1)],fill=110,width=cw); dc.line([(x0,y1),(x1,y1)],fill=110,width=cw)
coreimg=Image.new('RGBA',(S,S),(255,255,255,0)); coreimg.putalpha(core.filter(ImageFilter.GaussianBlur(6)))
img=Image.alpha_composite(img,coreimg)
out=sys.argv[1]
img.save(out+'/lumox-1024.png')
sizes=[16,20,24,32,40,48,64,128,256]
img.save(out+'/lumox.ico',sizes=[(s,s) for s in sizes])
small=img.resize((64,64),Image.LANCZOS); open(out+'/lumox-64.rgba','wb').write(small.tobytes())
small.save(out+'/preview64.png'); img.resize((256,256),Image.LANCZOS).save(out+'/preview256.png')
