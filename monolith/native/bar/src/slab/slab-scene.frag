#version 440
layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 o;
// the slab, the sea and the stars, one ray a pixel
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    mat4 tw;
    mat4 ringA;
    mat4 ringB;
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
    float yaw;
    float build;
    float lit;
    float split;
    float red;
    float pulse;
    float through;
    float scan;
    float ry;
    float off;
    float tiles;
};
#define T tm
layout(binding = 1) uniform sampler2D sky;
layout(binding = 2) uniform sampler2D face;
layout(binding = 3) uniform sampler2D desk;
layout(binding = 4) uniform sampler2D brick;
#define uv vec2(qt_TexCoord0.x, 1.0 - qt_TexCoord0.y)
vec4 tx(sampler2D s, vec2 p) { return texture(s, vec2(p.x, 1.0 - p.y)); }

float h1(float p){p=fract(p*.1031);p*=p+33.33;p*=p+p;return fract(p);}
float h2(vec2 p){vec3 q=fract(vec3(p.xyx)*.1031);q+=dot(q,q.yzx+33.33);return fract((q.x+q.y)*q.z);}
float vn(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);
 return mix(mix(h2(i),h2(i+vec2(1,0)),f.x),mix(h2(i+vec2(0,1)),h2(i+vec2(1,1)),f.x),f.y);}
mat2 rot(float a){float c=cos(a),s=sin(a);return mat2(c,-s,s,c);}
float turn(int k){return tw[k/4][k%4];}
const float PI=3.14159265,B=0.420;
vec3 skyT(vec3 d){float el=asin(clamp(d.y,0.,1.));return tx(sky,vec2(atan(d.x,-d.z)/6.28318+.5,sqrt(el/1.5708))).rgb;}
vec3 stars(vec3 d){
 vec3 s=vec3(0);
 for(int i=0;i<2;i++){float n=i==0?70.:130.;vec2 q=vec2(atan(d.x,-d.z)*n*.9,d.y*n);vec2 c=floor(q);float r=h2(c+float(i)*71.);
  if(r>.93){vec2 f=fract(q)-.5-(vec2(h2(c+3.),h2(c+5.))-.5)*.6;
   s+=mix(vec3(1),r>.97?c1:c2,.35)*exp(-dot(f,f)*(i==0?90.:60.))*(.56+.44*sin(T*(1.+3.*h2(c+8.))+r*900.))*(i==0?1.3:.6);}}
 return s*smoothstep(.02,.25,d.y)*(1.-red);}
bool bx(vec3 p,vec3 d,vec3 h,out float t,out vec3 n){
 vec3 m=1./(d+vec3(equal(d,vec3(0)))*1e-6),a=-p*m,k=abs(m)*h,t1=a-k,t2=a+k;
 float N=max(max(t1.x,t1.y),t1.z),F=min(min(t2.x,t2.y),t2.z);
 if(N>F||N<0.)return false;t=N;n=-sign(d)*step(t1.yzx,t1.xyz)*step(t1.zxy,t1.xyz);return true;}
struct H{float t;vec3 n,l,d;float k,part;};      // where, its normal, place on the layer, ray in the layer's own turn
bool slab(vec3 p,vec3 d,out H h){
 h.t=1e9;float w=2.3+split*1.3,t;vec3 n;
 vec3 q=p-vec3(0,B+4.5,0);
 if(!bx(q,d,vec3(w,4.6,w),t,n)&&(abs(q.x)>w||abs(q.z)>w||abs(q.y)>4.6))return false;
 for(int k=0;k<9;k++){
  float g=clamp(build*9.-float(k),0.,1.);if(g<=0.)continue;
  float a=yaw+turn(k);mat2 m=rot(a);vec3 lp=q-vec3(0,float(k)-4.,0),ld=d;lp.xz=m*lp.xz;ld.xz=m*ld.xz;
  float hy=.494*g,dy=(1.-g)*.5;lp.y+=dy;
  if(split<=0.){if(bx(lp,ld,vec3(2.,hy,.5),t,n)&&t<h.t){h=H(t,n,lp+ld*t,ld,float(k),0.);}}
  else for(int s=-1;s<2;s+=2){float o1=(1.+split)*float(s);
   if(bx(lp-vec3(o1,0,0),ld,vec3(1.,hy,.5),t,n)&&t<h.t){vec3 l=lp+ld*t;l.x-=split*float(s);h=H(t,n,l,ld,float(k),float(s));}}
 }
 return h.t<1e8;}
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
vec3 slabCol(H h,vec3 d,bool cheap){
 vec3 n=h.n;float a=yaw+turn(int(h.k));n.xz=rot(-a)*n.xz;
 float fr=.045+.75*pow(1.-max(0.,dot(-d,n)),4.);
 vec3 r=reflect(d,n);r.y=abs(r.y);
 float br=.75+.5*vn(h.l.xy*vec2(3.,90.)+h.k*17.);
 vec3 col=vec3(.0035,.005,.008)+skyT(r)*fr*br*1.5;
 float y=(h.k+.5+h.l.y),sy=.494-abs(h.l.y);
 vec3 hot=mix(c1,vec3(1.,.12,.06),red);
 bool front=abs(h.n.z)>.5;
 float loose=min(1.,abs(turn(int(h.k)))*2.2+split*2.);
 float pw=max(.012,h.t*tanf*1.6/ry),th=.012/pw;
 col+=hot*exp(-max(sy,0.)/pw)*th*(.10+1.7*loose+1.2*pulse)*lit;                 // light between the layers
 float ex=front?2.-abs(h.l.x):.5-abs(h.l.z);
 float run=pow(.5+.5*sin(y*.9-T*1.5+(front?0.:1.5)),12.);
 col+=mix(hot,vec3(1),.3)*exp(-max(ex,0.)/pw)*th*(.45+2.2*run+2.*pulse)*lit*(abs(h.n.y)>.5?loose:1.);    // and along its edges
 float sc=scan*11.-1.;col+=hot*exp(-abs(y-sc)*7.)*step(.001,scan)*step(scan,.999)*1.6;
 if(h.part!=0.&&abs(h.n.x)>.5&&h.l.x*h.part<.02)col+=mix(hot,vec3(1),.55)*(1.4+.8*vn(vec2(h.l.z*9.,y*3.+T*3.)));
 if(h.n.z>.5){                                                                // carved, with the light at the bottom
  vec2 q=fuv(h.l.xy,h.k);float lod=max(0.,log2(384.*h.t*tanf/ry));vec4 m=textureLod(face,flip(q),lod);float on=smoothstep(q.y*.7-.04,q.y*.7+.26,lit*1.05);
  if(m.r>.02){
   vec3 v=h.d;float D=.42,z=0.;vec2 st=v.xy/max(.12,-v.z)*D;int N=cheap?6:22;vec2 w=carved(h.l.xy,st,h.k,lod,m.r,N);z=w.x;
   vec3 deep=mix(hot*mix(.035,.85,z*z*z),mix(hot,vec3(1.),.62)*(1.05+.12*sin(T*1.3+y)),w.y);
   if(q.y<.31)deep=mix(hot,vec3(1.),.6)*.95;                                 // the date: small, so only lit
   col=mix(col,deep*on,m.r);
  }
  col=mix(col,mix(mix(c2,vec3(1),.35),vec3(1.,.16,.08),red)*1.5,m.g*lit);
  col+=hot*m.b*.05*on;
 }
 return col;}
vec3 wave(vec2 p,float t){
 vec2 g=vec2(0);float a=.034,f=.55;vec2 q=p;
 for(int i=0;i<8;i++){float an=float(i)*2.4+.6;vec2 d=vec2(cos(an),sin(an));float ph=dot(q,d)*f+T*(.55+.22*float(i));
  g+=d*cos(ph)*a*f/(1.+t*t*f*.0009);q+=d*sin(ph)*.35/f;a*=.72;f*=1.55;}
 return vec3(-g.x,1.,-g.y);}
void main(){
 vec2 s=uv*2.-1.;s.x-=off;vec3 rd=normalize(cF+cR*s.x*tanf*asp+cU*s.y*tanf);
 vec3 col;float t=1e4,raw=0.;H h;
 vec4 br=tiles>.5?tx(brick,uv):vec4(0);
 if(br.a>.25){o=vec4(br.rgb,clamp(br.a*2.-1.,0.,1.));return;}
 bool hs=slab(ro,rd,h);
 float gate=0.;
 if(split>0.&&rd.z<0.){float tz=-ro.z/rd.z;vec3 p=ro+rd*tz;          // the desktop waits in the gap
  if(tz>0.&&abs(p.x)<split*1.02&&p.y>B&&p.y<B+9.&&tz<h.t)gate=1.;}
 if(hs){col=slabCol(h,rd,false);t=h.t;}
 else if(rd.y<-.0005){
  t=-ro.y/rd.y;vec3 p=ro+rd*t;vec3 n=wave(p.xz,t);float crest=0.;
  for(int i=0;i<8;i++){vec4 r=i<4?ringA[i]:ringB[i-4];if(r.w<=0.)continue;vec2 q=p.xz-r.xy;float l=length(q)+1e-3,x=l-r.z;
   float e=exp(-x*x*3.)*r.w/(1.+r.z*.12);n.xz+=q/l*sin(x*5.)*e*.34;crest+=e*max(0.,cos(x*5.));}
  n=normalize(n);vec3 rr=reflect(rd,n);rr.y=abs(rr.y)+.002;
  float fr=.06+.94*pow(1.-max(0.,dot(-rd,n)),4.);H g;
  vec3 m=skyT(rr);
  if(slab(p,rr,g))m=slabCol(g,rr,true);
  col=m*fr*1.15+vec3(.001,.0035,.006);
  vec3 hot=mix(c1,vec3(1.,.12,.06),red);
  float dl=length(p.xz*vec2(.8,1.));
  col+=hot*lit*(.10/(1.+dl*dl*.16))*(.5+n.x*2.+n.z*3.)*build;
  col+=hot*crest*.24*(.4+lit);
  float gl=pow(max(0.,dot(rr,normalize(vec3(0.,.27,-1.)))),900.);col+=mix(c1,vec3(1),.6)*gl*2.2*(.4+.6*lit)*(1.-red);
  col=mix(col,skyT(normalize(vec3(rd.x,.012,rd.z))),1.-exp(-t*.0085));
 }else{
  col=skyT(rd)+stars(rd);
  float ep=floor(T/6.5),ft=fract(T/6.5)*6.5;                         // now and then one falls
  vec2 a=vec2(h1(ep)*2.2-1.1,.42+.35*h1(ep+4.)),q=vec2(atan(rd.x,-rd.z),rd.y)-a,dr=normalize(vec2(h1(ep+2.)>.5?1.:-1.,-.42));
  float al=dot(q,dr)-ft*1.1,ac=dot(q,vec2(-dr.y,dr.x));
  col+=vec3(1.)*exp(-ac*ac*2.5e5)*smoothstep(-.28,0.,al)*step(al,0.)*smoothstep(.75,.2,ft)*1.6*(1.-red);
 }
 if(gate>0.||through>0.){
  vec3 D=tx(desk,uv).rgb;float k=max(gate,through);
  col=mix(col,D,k);raw=k;t=mix(t,2.,k);}
 if(!hs&&rd.y<0.)col+=br.rgb;
 o=vec4(col,raw);}
