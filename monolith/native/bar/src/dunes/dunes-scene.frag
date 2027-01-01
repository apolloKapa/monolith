#version 440
layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 o;
// the dunes, the time standing in them, the planet and the falling stars: one ray a pixel
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    mat4 tw;
    mat4 stA;
    mat4 stB;
    vec3 ro;
    vec3 cR;
    vec3 cU;
    vec3 cF;
    vec3 c1;
    vec3 c2;
    vec3 c3;
    float tm;
    float asp;
    float tanf;
    float build;
    float lit;
    float split;
    float red;
    float pulse;
    float through;
    float ry;
    float off;
    float tiles;
    float sec;
    float storm;
    float wind;
    float trail;
    float turnS;
    float logo;
    float mono;
    float yaw;
    float scan;
};
layout(binding = 1) uniform sampler2D sky;
layout(binding = 2) uniform sampler2D face;
layout(binding = 3) uniform sampler2D desk;
layout(binding = 4) uniform sampler2D brick;
layout(binding = 5) uniform sampler2D land;
#define T tm
#define uv vec2(qt_TexCoord0.x, 1.0 - qt_TexCoord0.y)
vec4 tx(sampler2D s, vec2 p) { return textureLod(s, vec2(p.x, 1.0 - p.y), 0.); }
float h1(float p){p=fract(p*.1031);p*=p+33.33;p*=p+p;return fract(p);}
float h2(vec2 p){vec3 q=fract(vec3(p.xyx)*.1031);q+=dot(q,q.yzx+33.33);return fract((q.x+q.y)*q.z);}
float vn(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*f*(f*(f*6.-15.)+10.);
 return mix(mix(h2(i),h2(i+vec2(1,0)),f.x),mix(h2(i+vec2(0,1)),h2(i+vec2(1,1)),f.x),f.y);}
mat2 rot(float a){float c=cos(a),s=sin(a);return mat2(c,-s,s,c);}
vec3 hot,pale;
// how much colour there is in its colours: none in black and white, and then nothing here may have any
float tint(){return smoothstep(.02,.15,max(c1.r,max(c1.g,c1.b))-min(c1.r,min(c1.g,c1.b)));}
vec3 skyT(vec3 d){float el=asin(clamp(d.y,0.,1.));return tx(sky,vec2(atan(d.x,-d.z)/6.28318+.5,sqrt(el/1.5708))).rgb;}
vec4 ground(vec2 p){float kx=tanf*asp*(1.1+abs(off))+.3,d=max(18.-p.y,2.);return tx(land,vec2(p.x/(2.*kx*d)+.5,log(d*.5)/4.2485));}
// the small stars. While the password is looked at the sky turns, and each one draws a line round the pole
vec3 stars(vec3 d){
 vec3 s=vec3(0),p=normalize(vec3(-.18,.55,-.82)),x=normalize(cross(p,vec3(0,1,0))),y=cross(x,p);
 float r=acos(clamp(dot(d,p),-1.,1.)),a=atan(dot(d,x),dot(d,y))+turnS,sr=max(.04,sin(r));
 for(int i=0;i<3;i++){float n=i==0?40.:i==1?82.:150.,ring=floor(r*n)+.5,na=floor(6.28318*sin(min(ring/n,1.57))*n)+1.;
  vec2 q=vec2(a/6.28318*na,r*n),c=vec2(mod(floor(q.x),na),floor(q.y));float k=h2(c+float(i)*71.);
  if(k<.90&&trail<.01)continue;
  for(int j=0;j<=(trail>.01?2:0);j++){vec2 cc=vec2(mod(c.x+float(j),na),c.y);k=h2(cc+float(i)*71.);if(k<.90)continue;
   vec2 f=vec2(fract(q.x)-float(j),fract(q.y))-.5-(vec2(h2(cc+3.),h2(cc+5.))-.5)*.6;
   f.x=f.x-clamp(f.x,-trail*2.2,0.);
   s+=mix(vec3(1),k>.95?c1:c2,.35)*exp(-dot(f,f)*(i==0?620.:i==1?300.:130.)/(k>.985?2.2:1.))*(.6+.4*sin(T*(1.+3.*h2(cc+8.))+k*900.))*(i==0?3.0:i==1?1.7:.8)*(k>.985?1.8:1.);}}
 return s*smoothstep(.015,.22,d.y);}
// the ones that fall behind it all: twenty-six places a star can fall from, each in its own time
vec3 falling(vec3 d){
 vec3 s=vec3(0);vec2 v=vec2(atan(d.x,-d.z),d.y);
 for(int i=0;i<26;i++){float n=float(i),per=1.5+2.3*h1(n+.5),at=T/per+h1(n*7.3),ep=floor(at),ft=fract(at)*per,life=.55+.75*h1(ep+n*3.1);
  if(ft>life*1.35||h1(ep*1.7+n*13.)>storm*1.4)continue;
  float big=h1(ep*2.3+n*5.);big=big>.86?2.6:.55+big;
  vec2 a=vec2((h1(ep+n*17.)-.34)*1.75*max(1.,asp*.56),.13+.42*h1(ep*3.+n)),dr=normalize(vec2(-.80-.25*h1(ep+n),-.50-.20*h1(ep+n+4.)));
  vec2 q=v-a;float al=dot(q,dr)-ft*(.62+.35*big),ac=dot(q,vec2(-dr.y,dr.x)),len=.20+.13*big,lim=.17*sqrt(big);if(al>lim||al<-len-lim||abs(ac)>lim)continue;
  float w=.00085*(.75+big*.22)*(1.+max(0.,al+len)/len*.8),on=smoothstep(life*1.35,life*.55,ft)*smoothstep(0.,.08,ft);
  float body=exp(-ac*ac/(w*w))*smoothstep(-len,0.,al)*step(al,0.);body*=body*.6+.4;
  float head=exp(-(ac*ac+al*al)/(w*w*7.));
  float halo=exp(-(ac*ac+al*al)*900./big);
  s+=(mix(hot,vec3(1),.35+.65*smoothstep(-len,0.,al))*body*1.5+vec3(1)*head*2.1+hot*halo*.10)*on*big;}
 return s*smoothstep(-.01,.05,d.y);}
// a great ringed planet, lit from under the horizon
vec4 planet(vec3 d){
 vec3 c=normalize(vec3(.40,.222,-1.)),x=normalize(cross(c,vec3(0,1,0))),y=cross(x,c);float k=dot(d,c);if(k<.8)return vec4(0);
 vec2 p=vec2(dot(d,x),dot(d,y))/k/.088;float r2=dot(p,p),px=1.6*tanf/ry/.088*2.;vec4 o=vec4(0);
 vec3 L=normalize(vec3(-.72,-.45,.42));
 if(r2<1.){vec3 n=vec3(p,sqrt(1.-r2));float l=max(0.,dot(n,L)+.06);vec2 b=rot(.42)*p;
  float band=.72+.45*vn(vec2(b.x*.7+T*.01,b.y*9.+vn(b*3.)*1.2));
  vec3 cl=mix(c2,mix(c1,vec3(1,.8,.7),.45),band-.35)*band*pow(l,1.15)*.62+mix(c2,c1,.4)*pow(1.-n.z,3.)*.22;
  float e=smoothstep(1.,1.-px*2.,r2);o=vec4(cl,e);}
 vec2 q=rot(.42)*p;q.y*=3.9;float rr=length(q),f=smoothstep(1.36,1.42,rr)*smoothstep(2.25,2.18,rr)*(1.-.85*smoothstep(.03,.0,abs(rr-1.86)));
 if(f>0.&&!(r2<1.&&q.y>0.)){float g=(.35+.65*vn(vec2(rr*26.,3.)))*f;
  vec3 cl=mix(c2,mix(c1,vec3(1),.35),vn(vec2(rr*9.,1.)))*.34*(.25+.75*smoothstep(-1.6,1.4,dot(p,L.xy)));o=vec4(mix(o.rgb*o.a,cl,g*.8),max(o.a,g*.8))*vec4(vec3(1),1);if(o.a>0.)o.rgb/=max(o.a,1e-3);}
 return o;}
struct H{float t;vec3 n,l;float k,front;};
const vec3 HB=vec3(1.17,1.95,.40);
bool bx(vec3 p,vec3 d,vec3 h,out float t,out float F,out vec3 n){
 vec3 m=1./(d+vec3(equal(d,vec3(0)))*1e-6),a=-p*m,k=abs(m)*h,t1=a-k,t2=a+k;
 float N=max(max(t1.x,t1.y),t1.z);F=min(min(t2.x,t2.y),t2.z);if(N>F||F<0.)return false;
 t=max(N,0.);n=-sign(d)*step(t1.yzx,t1.xyz)*step(t1.zxy,t1.xyz);return true;}
vec2 cell(vec2 l,int k){return vec2((l.x/2.4+.5+float(k&1))*.5,(float(k>>1)+.5-l.y/4.)*.37037);}
float cut(vec2 l,int k,float lod){return abs(l.x)>1.19||abs(l.y)>1.99?0.:textureLod(face,cell(l,k),lod).r;}
vec3 place(int k){float g=clamp(build*1.9-float(k)*.3,0.,1.);g=g*g*(3.-2.*g);return vec3((float(k)-1.5)*2.38+(k<2?-.55:.55),2.02-(1.-g)*4.4,0.);}
// the four numbers, each cut out of a block of glass
bool time4(vec3 p,vec3 d,out H h){
 h.t=1e9;float t,F;vec3 n;
 if(build<=0.||!bx(p-vec3(0,2.,0),d,vec3(6.,2.2,1.4),t,F,n))return false;
 for(int k=0;k<4;k++){
  vec3 q=p-place(k),e=d;float a=tw[k/4][k%4];mat2 m=rot(a);q.xz=m*q.xz;e.xz=m*e.xz;
  if(!bx(q,e,HB,t,F,n)||t>h.t)continue;
  float st=(F-t)/20.;st=max(st,.012);float s=t+1e-3;bool first=cut((q+e*s).xy,k,0.)>.5,hit=first;
  if(!first)for(int i=0;i<20;i++){s+=st;if(s>F)break;if(cut((q+e*s).xy,k,0.)>.5){hit=true;break;}}
  if(!hit||s>=h.t)continue;
  if(!first){float lo=s-st,hi=s;for(int i=0;i<4;i++){float mi=.5*(lo+hi);if(cut((q+e*mi).xy,k,0.)>.5)hi=mi;else lo=mi;}s=hi;
   vec2 l=(q+e*s).xy;float w=.05;vec2 g=vec2(cut(l-vec2(w,0),k,2.5)-cut(l+vec2(w,0),k,2.5),cut(l-vec2(0,w),k,2.5)-cut(l+vec2(0,w),k,2.5));n=normalize(vec3(g+1e-4,0.));}
  h=H(s,n,q+e*s,float(k),first&&abs(n.z)>.5?1.:0.);h.n.xz=rot(-a)*h.n.xz;}
 return h.t<1e8;}
vec3 glass(H h,vec3 d){
 int k=int(h.k);float in4=cut(h.l.xy,k,4.2),rim=(1.-smoothstep(.50,.84,cut(h.l.xy,k,2.8)))*smoothstep(.40,.95,cut(h.l.xy,k,max(0.,log2(320.*h.t*tanf/ry)))),y=(h.l.y+1.95)/3.9;
 vec3 r=reflect(d,h.n);r.y=abs(r.y);float fr=.05+.75*pow(1.-max(0.,dot(-d,h.n)),4.);
 // the sand in it: as high as the minute is old, its top uneven, grains trickling down onto it
 float top=sec*1.04-.02+.014*sin(h.l.x*5.+T*1.3+float(k))+.012*vn(vec2(h.l.x*9.,T*.7)),full=smoothstep(.006,-.006,y-top);
 float gr=vn(h.l.xy*vec2(46.,46.)+h.l.z*30.),run=step(.93,h1(floor(h.l.x*34.)+float(k)*40.))*pow(vn(vec2(floor(h.l.x*34.),y*17.+T*9.)),6.)*(1.-full);
 vec2 gc=h.l.xy*62.;float gs=h2(floor(gc)+float(k)*17.);vec2 gf=fract(gc)-.5;float sp=step(.90,gs)*(.5+.5*sin(gs*700.+T*1.6))*min(1.,1.7*exp(-dot(gf,gf)*9.));gs=vn(gc+float(k)*17.);
 vec3 body=mix(mix(c2,hot,.55),mix(hot,pale,.55),.15+.75*y)*(.30+.16*gr+.16*gs)*(1.+.7*pulse)+pale*sp*.34;
 vec3 empty=mix(c2,hot,.55)*(.20+.16*y)+skyT(r)*fr*1.3+pale*run*.8;
 vec3 col=mix(empty,body,full);
 col+=pale*exp(-abs(y-top)*110.)*.8;
 if(h.front>.5)col+=mix(hot,pale,.75)*rim*(.80+.7*pulse);
 else{float dp=clamp((.4-h.l.z)/.8,0.,1.);col=mix(hot*.85,c2*.16,dp)*(.35+.75*full)+skyT(r)*fr*1.6+hot*exp(-(.4-h.l.z)*16.)*.8;}
 return mix(vec3(.006,.005,.014)+skyT(r)*fr,col,lit*.94+.06);}
// ── the Slab's own slab, standing in the sand: nine layers that turn by themselves, the time cut into it ──
const float B=-.06;
float turn(int k){return tw[k/4][k%4];}
float rise(){float b=clamp(build,0.,1.);b=1.-(1.-b)*(1.-b)*(1.-b);return (b-1.)*9.6;}
bool slab(vec3 p,vec3 d,out H h){
 h.t=1e9;float t,F;vec3 n,q=p-vec3(0,B+4.5+rise(),0);
 if(build<=0.||!bx(q,d,vec3(2.08,4.6,2.08),t,F,n))return false;
 for(int k=0;k<9;k++){
  float a=yaw+turn(k);mat2 m=rot(a);vec3 lp=q-vec3(0,float(k)-4.,0),ld=d;lp.xz=m*lp.xz;ld.xz=m*ld.xz;
  if(bx(lp,ld,vec3(2.,.494,.5),t,F,n)&&t<h.t)h=H(t,n,lp+ld*t,float(k),0.);}
 return h.t<1e8;}
// how much of the light gets past it
float shade(vec3 p,vec3 L){
 vec3 q=p-vec3(0,B+4.5+rise(),0),d=L;mat2 m=rot(yaw);q.xz=m*q.xz;d.xz=m*d.xz;
 vec3 i=1./(d+vec3(equal(d,vec3(0)))*1e-6),a=-q*i,k=abs(i)*vec3(2.,4.5,.5),t1=a-k,t2=a+k;
 float N=max(max(t1.x,t1.y),t1.z),F=min(min(t2.x,t2.y),t2.z);
 return F<0.?1.:smoothstep(0.,.5+.05*max(N,0.),N-F+.25);}
vec2 fuv(vec2 l,float k){return vec2(l.x/4.+.5,(k+.5+l.y)/9.);}
vec2 flip(vec2 q){return vec2(q.x,1.-q.y);}
// (how far in the wall is that the eye meets, found to a hair, not to the nearest step: steps show as little stairs.
// The cut is read as soft as a point of the screen is big, so its edges aren't jagged. y: how much of the back is seen)
vec2 carved(vec2 l,vec2 st,float k,float lod,float c0,int N){
 float a=0.,b=-1.,mn=c0;
 for(int i=1;i<=N;i++){float z=float(i)/float(N),c=textureLod(face,flip(fuv(l+st*z,k)),lod).r;mn=min(mn,c);if(c<.5){b=z;break;}a=z;}
 if(b<0.)return vec2(1.,smoothstep(.5,.9,mn));
 if(c0<.5)return vec2(0.);
 for(int i=0;i<5;i++){float z=.5*(a+b);if(textureLod(face,flip(fuv(l+st*z,k)),lod).r<.5)b=z;else a=z;}
 return vec2(.5*(a+b),0.);}
vec3 slabCol(H h,vec3 d){
 float a=yaw+turn(int(h.k));vec3 n=h.n;n.xz=rot(-a)*n.xz;vec3 ld=d;ld.xz=rot(a)*ld.xz;
 float fr=.05+.75*pow(1.-max(0.,dot(-d,n)),4.);vec3 r=reflect(d,n);r.y=abs(r.y);
 float br=.75+.5*vn(h.l.xy*vec2(3.,90.)+h.k*17.);
 vec3 col=vec3(.0035,.004,.008)+skyT(r)*fr*br*1.7;
 // (the last of the sun along the side it comes from; the sand's own light low on it)
 vec3 K=normalize(vec3(-.86,.30,-.42));col+=mix(c1,vec3(1.,.62,.42),.34*tint())*max(0.,dot(n,K))*.16*br;
 float y=h.k+.5+h.l.y,sy=.494-abs(h.l.y);col+=c1*.02*exp(-y*.9)*(1.-abs(n.y));
 bool front=abs(h.n.z)>.5;float loose=min(1.,abs(turn(int(h.k)))*2.2);
 float pw=max(.010,h.t*tanf*1.6/ry),th=.010/pw;
 col+=hot*exp(-max(sy,0.)/pw)*th*(.14+1.5*loose+1.1*pulse)*lit;
 float ex=front?2.-abs(h.l.x):.5-abs(h.l.z),run=pow(.5+.5*sin(y*.9-T*1.5+(front?0.:1.5)),12.);
 col+=mix(hot,vec3(1),.3)*exp(-max(ex,0.)/pw)*th*(.45+1.6*run+1.8*pulse)*lit*(abs(h.n.y)>.5?loose:1.);
 float sc=scan*11.-1.;col+=hot*exp(-abs(y-sc)*7.)*step(.001,scan)*step(scan,.999)*1.2;
 if(h.n.z>.5){
  vec2 q=fuv(h.l.xy,h.k);float lod=max(0.,log2(384.*h.t*tanf/ry));vec4 m=textureLod(face,flip(q),lod);float on=smoothstep(q.y*.7-.04,q.y*.7+.26,lit*1.05);
  if(m.r>.02){vec3 v=ld;float D=.42,z=0.;vec2 st=v.xy/max(.12,-v.z)*D;vec2 w=carved(h.l.xy,st,h.k,lod,m.r,24);z=w.x;
   vec3 deep=mix(hot*mix(.03,.70,z*z*z),mix(hot,vec3(1.),.50)*(.80+.10*sin(T*1.3+y)+.6*pulse),w.y);
   if(q.y<.31)deep=mix(hot,vec3(1.),.6)*.90;
   col=mix(col,deep*on,m.r);}
  col=mix(col,mix(mix(c2,vec3(1),.45),vec3(1.,.16,.08),red)*1.25,m.g*lit);}
 return col;}
// Monolith's own mark: a slab as high as a tower with one lit edge, floating over the dunes. It turns once while
// the password is looked at
vec3 LC(){return vec3(0.,9.15+.16*sin(T*.5)-(1.-lit)*.9,-16.);}
bool mark(vec3 p,vec3 d,out float t,out vec3 col){
 vec3 q=p-LC(),e=d,n;float F,g=smoothstep(0.,1.,trail),a=.30*sin(T*.21+.5)+6.28318*g;mat2 m=rot(a);q.xz=m*q.xz;e.xz=m*e.xz;
 vec3 h=vec3(1.5,3.3,.46);col=vec3(0);if(!bx(q,e,h,t,F,n))return false;
 vec3 l=q+e*t,wn=n;wn.xz=rot(-a)*n.xz;vec3 r=reflect(d,wn);vec3 edge=mix(mix(vec3(.06),vec3(1.,.115,.018),tint()),vec3(1.,.08,.03),red),face_=mix(mix(vec3(.80),vec3(.86,.78,.70),tint()),pale,.5);
 float x=l.x*(n.z<0.?-1.:1.),w=fwidth(x)+1e-4,y=l.y/6.6+.5;
 // (the light runs up it as it comes on)
 float on=smoothstep(0.,.12,lit*1.25-y);
 if(abs(n.z)>.5){float s=smoothstep(-.9+w,-.9-w,x);
  col=mix(face_*(.30+.25*y+.04*vn(l.xy*vec2(9.,2.)))*(1.+.55*pulse)+edge*.30*exp(-max(0.,x+.9)*3.2),edge*(1.15+.7*pulse),s);}
 else col=n.x*-1.>.5&&true?edge*(.95+.6*pulse):face_*(n.y<-.5?.55:.13);
 col=mix(vec3(.010,.008,.02)+skyT(vec3(r.x,abs(r.y),r.z))*.16,col,on);return true;}
void main(){
 vec2 s=uv*2.-1.;s.x-=off;vec3 rd=normalize(cF+cR*s.x*tanf*asp+cU*s.y*tanf);
 vec4 br=tiles>.5?tx(brick,uv):vec4(0);
 if(br.a>.25){o=vec4(br.rgb,clamp(br.a*2.-1.,0.,1.));return;}
 hot=mix(c1,vec3(1.,.10,.04),red);pale=mix(mix(c1,vec3(1),.72),vec3(1.,.36,.22),red*.8);
 vec3 col;float raw=0.,far=130.;
 // ── the land ──
 float t=rd.y>0.?20.:5.,was=t,hit=-1.,ta=t,tb=t,ca=1e9,cb=1e9;  // (looking up: nothing near is as high as the eye)
 for(int i=0;i<120;i++){vec3 p=ro+rd*t;if(t>far||(p.y>12.5&&rd.y>=0.))break;float c=p.y-ground(p.xz).r;if(c<0.){hit=t;break;}
  // (past a crest it came close to: was there a bit of it between the two? Else far hills get ragged edges)
  if(c>cb&&cb<ca&&cb<.03*tb){float lo=ta,hi=t;for(int j=0;j<4;j++){float u=mix(lo,hi,.38),v=mix(lo,hi,.62);vec3 x=ro+rd*u,y=ro+rd*v;if(x.y-ground(x.xz).r<y.y-ground(y.xz).r)hi=v;else lo=u;}
   float m=.5*(lo+hi);vec3 x=ro+rd*m;if(x.y<ground(x.xz).r){was=ta;hit=m;break;}}
  ca=cb;ta=tb;cb=c;tb=t;was=t;t+=clamp(c*.70,.0085*t,.13*t);}
 if(hit>0.){float lo=was,hi=hit;for(int i=0;i<5;i++){float m=.5*(lo+hi);vec3 p=ro+rd*m;if(p.y<ground(p.xz).r)hi=m;else lo=m;}t=hi;}else t=far;
 H h;bool hs=mono>.5?slab(ro,rd,h):time4(ro,rd,h);if(hs&&h.t>t)hs=false;
 vec3 K=normalize(vec3(-.86,.30,-.42)),warm=mix(c1,vec3(1.,.62,.42),.34*tint());warm=mix(warm,vec3(1.,.12,.05),red);
 if(hs){t=h.t;col=mono>.5?slabCol(h,rd):glass(h,rd);}
 else if(hit>0.){
  vec3 p=ro+rd*t;vec4 g=ground(p.xz);float fine=1./(1.+t*t*.0035);
  // wind ripples, finer ones on them
  vec2 wd=normalize(vec2(.93,.36));float ph=dot(p.xz,wd)*7.5+vn(p.xz*.8)*5.+vn(p.xz*2.3)*1.5-T*.10;
  float rp=cos(ph)*(.65+.35*sin(ph));
  vec3 n=vec3(g.g,1.,g.b);n.xz-=wd*rp*.27*fine*smoothstep(1.5,.3,length(g.gb));
  n.xz+=(vec2(vn(p.xz*38.),vn(p.xz*38.+9.))-.5)*.22/(1.+t*t*.02);n=normalize(n);
  float sh=1.,q=.25;for(int i=0;i<12;i++){vec3 k=p+K*q;sh=min(sh,7.*(k.y-ground(k.xz).r+.03)/q);q*=1.42;if(sh<0.)break;}sh=clamp(sh,0.,1.);if(mono>.5)sh*=shade(p,K);
  float key=max(0.,dot(n,K))*sh,rim=pow(clamp(1.-dot(-rd,n),0.,1.),3.);
  vec3 alb=mix(vec3(.62,.50,.66),vec3(.95,.72,.66),vn(p.xz*.2)*.5+.3);alb=mix(vec3(dot(alb,vec3(.33))),alb,tint());
  vec3 am=(c3*.085+c2*.012)*(.35+.65*n.y)+skyT(normalize(vec3(n.x,.14,-1.)))*.10*max(0.,.45-n.z);
  col=alb*(am+warm*smoothstep(.10,.85,key)*.74)+warm*rim*.05*sh;
  // grains that catch the light
  vec2 gc=p.xz*(t<12.?42.:20.),gi=floor(gc);float gs=h2(gi);vec2 gf=fract(gc)-.5;
  if(gs>.955)col+=mix(pale,warm,.3)*pow(max(0.,sin(gs*931.+T*1.1+dot(rd.xy,vec2(90.,60.)))),14.)*exp(-dot(gf,gf)*18.)*(.35+key)*2.6*smoothstep(46.,10.,t);
  // the light the time gives, and its own shape laid faintly on the sand before it
  float lx=smoothstep(8.5,2.,abs(p.x)),lz=p.z>0.?exp(-p.z*.34):exp(p.z*.55);
  float nz=max(0.,dot(n,normalize(vec3(-p.x*.15,1.3,-p.z))));
  col+=alb*hot*lx*lz*(.05+.24*nz)*lit*(.55+.6*pulse)*(1.-mono);
  if(logo>.5&&mono<.5){vec2 v=p.xz-vec2(0.,-16.);float q=dot(v,v);col+=alb*mix(hot,pale,.35)*(.55+.45*pulse)*lit*max(0.,n.y)*.5/(1.+q*.10+q*q*.0016);}
  // (the light in what's cut into the slab, on the sand before it)
  if(mono>.5){vec3 v=vec3(0.,2.6,.5)-p;v.xz-=0.;float d2=dot(v,v),f=smoothstep(-.2,2.2,(rot(yaw)*p.xz).y);col+=alb*mix(hot,pale,.2)*lit*(.55+.8*pulse)*f*max(0.,dot(n,v)/sqrt(d2))*3.4/(5.+d2);}
  // what's written in the sand: the date, and a fallen star for each character
  if(mono<.5&&abs(p.x)<4.5&&p.z>.75&&p.z<5.25){vec2 q=vec2(p.x/9.+.5,.740741+(p.z-.75)/4.5*.259259);
   vec4 m=textureLod(face,q,0.);float a=smoothstep(.25,.75,m.r),b=smoothstep(.2,.7,m.g);
   float dz=textureLod(face,q-vec2(0.,.006),0.).r-textureLod(face,q+vec2(0.,.006),0.).r;
   col=mix(col,col*.35+mix(hot,pale,.6)*.95,a*lit)+pale*dz*.35*lit;
   float gl=textureLod(face,q,4.5).g,mk=smoothstep(.10,.55,textureLod(face,q,2.2).g);col+=(mix(hot,pale,.8)*(mk*1.05+b*.5)+hot*gl*.25)*lit*(1.-red*.6);}
  // stars that struck: their light, the wave that runs from them
  col+=mix(hot,pale,.35)*min(g.a,1.2)*(.10+.20*lit);
  for(int i=0;i<8;i++){vec4 r=i<4?stA[i]:stB[i-4];if(r.w<=0.)continue;float age=r.z;
   vec3 lp=vec3(r.x,.5,r.y)+(age<0.?vec3(.52,.80,-.30)*(-age)*42.:vec3(0));vec3 lv=lp-p;float d2=dot(lv,lv);
   float pw=age<0.?exp(age*6.)*.9:exp(-age*4.2)*.80;col+=alb*mix(hot,pale,.5)*r.w*pw*max(0.,dot(n,lv)/sqrt(d2+.01)*.8+.2)*2.5/(1.5+d2*(.40/r.w));}
  col=mix(col,skyT(normalize(vec3(rd.x,.016,rd.z))),(1.-exp(-t*t*.00011-t*.0012))*.80);
 }else{
  vec4 pl=planet(rd);col=mix(skyT(rd)+stars(rd)*(1.-red),pl.rgb*(1.-red*.5)+skyT(rd)*.7,pl.a)+falling(rd);
  t=far;raw=.002;  // (the sky: nothing in it to smooth)
 }
 // the logo over it all: in front of the hills, behind the time; its light under it
 if(logo>.5&&mono<.5){vec3 lc=LC(),mc;float mt;vec3 w=lc-ro;float tc=dot(rd,w);vec3 x=ro+rd*tc-lc;x=abs(x)-vec3(1.5,3.3,0.);float q=length(max(x,0.));
  if(tc<t){col+=mix(hot,pale,.25)*exp(-q*2.2)*(.035+.12*pulse)*lit*(1.-.45*step(t,90.));
   float by=ro.y+rd.y*tc;vec2 bp=vec2(ro.x+rd.x*tc,lc.y-3.3-by);if(bp.y>0.)col+=mix(hot,pale,.4)*exp(-bp.x*bp.x/(.25+bp.y*.55))*exp(-bp.y*.42)*.07*lit;}
  if(mark(ro,rd,mt,mc)&&mt<t){col=mc;t=mt;raw=0.;}}
 // the two points between the hours and the minutes: small suns
 // (none where the time is switched off)
 if(mono<.5&&textureLod(face,vec2(.25,.19),7.).r+textureLod(face,vec2(.75,.19),7.).r>.02)for(int i=0;i<2;i++){vec3 c=vec3(0.,(i==0?1.35:2.75)-(1.-smoothstep(.55,.95,build))*4.2,0.)-ro;float b=dot(c,rd),q=dot(c,c)-b*b;if(b>t&&q<.5)continue;
  float beat=.86+.14*cos(sec*60.*6.28318),R=.21;col+=(smoothstep(R*R,R*R*.72,q)*pale*1.15+hot*.012/(q+.05)*exp(-q*2.6))*beat*lit*step(.55,build);}
 // ── sand in the wind, thin over the ground ──
 // (where the view goes up it is soon over all of it)
 if(wind>0.&&rd.y<.10){float a=0.,T0=min(t,42.);float j=h2(gl_FragCoord.xy+fract(T)*61.);
  for(int i=0;i<9;i++){float q=T0*(.22+.78*(float(i)+j)/9.);vec3 p=ro+rd*q;float c=p.y-ground(p.xz).r;if(c>1.9)continue;
   float n=vn(vec2(p.x*.42-T*(3.2+2.*wind),p.z*.9+p.y*2.4));a+=exp(-max(c,0.)*(3.3-1.3*min(wind,1.6)))*n*n*n*1.5;}
  a=1.-exp(-a*.20*wind);col=mix(col,mix(warm*.20,skyT(normalize(vec3(rd.x,.03,rd.z)))*1.1,.5)+hot*.05*lit,a*.62);}
 // ── stars on their way down here ──
 for(int i=0;i<8;i++){vec4 r=i<4?stA[i]:stB[i-4];if(r.w<=0.)continue;float age=r.z;vec3 D=vec3(.5205,.8007,-.3003),b0=vec3(r.x,.25,r.y);
  if(age<0.){vec3 hd=b0+D*(-age)*42.,w=hd-ro;float L=5.+4.*r.w,b=dot(rd,D),c=dot(rd,w),e=dot(D,w),dn=max(1e-4,1.-b*b),sc=clamp((b*c-e)/dn,0.,L),tc=dot(rd,w+D*sc);
    if(tc>0.&&tc<t+1.){vec3 x=ro+rd*tc-hd-D*sc;float q=dot(x,x)/(tc*tc),k=1.-sc/L,wd=1.9e-6*(1.+r.w)*(.25+k);
     col+=mix(hot,vec3(1),k*k)*k*k*(wd/(q+wd))*2.4+hot*k*k*k*.00005/(q+.00012)*.55;}}
  else if(age<1.1){vec3 w=b0-ro;float tc=dot(rd,w);if(tc<t+2.5){vec3 x=ro+rd*tc-b0;float q=dot(x,x);
     col+=mix(hot,pale,.6)*(exp(-q*2.2/(r.w*r.w))*exp(-age*9.)*2.0+exp(-dot(x.xz,x.xz)*9./(1.+age*5.))*exp(-max(0.,x.y)*.33)*step(-.3,x.y)*exp(-age*5.5)*.38)*min(1.4,r.w);}}}
 if(!hs&&hit<0.)col+=br.rgb;
 // (a wrong password: a red storm)
 if(red>.001)col=mix(col,dot(col,vec3(.36,.44,.20))*vec3(1.75,.22,.12),min(1.,red*.95));
 // ── all of it blows away: from the middle out, along an edge that burns ──
 float gate=0.;
 if(split>0.){vec2 c=vec2(s.x*asp,s.y+.1);float R=length(vec2(asp*(1.+abs(off)),1.1)),a=atan(c.y,c.x);
  float n=vn(c*2.6+vec2(-T*1.5,3.))*.55+vn(c*7.+vec2(-T*3.,1.))*.3+vn(vec2(a*9.,length(c)*3.-T*4.))*.25;
  float e=split*(R+.62)-length(c)-(n-.1)*.62*min(1.,split*5.);
  gate=smoothstep(0.,.02,e);float ed=exp(-abs(e)*13.)+.35*exp(-abs(e)*4.);col+=mix(hot,pale,.5)*ed*1.05*(1.-gate);
  float gq=h2(floor(gl_FragCoord.xy/2.));if(e<0.&&e>-.25&&gq>1.+e*4.-.05)gate=max(gate,.8);}
 if(gate>0.||through>0.){vec3 D=tx(desk,uv).rgb;float k=max(gate,through);col=mix(col,D,k);raw=k;}
 o=vec4(max(col,0.),raw);}
