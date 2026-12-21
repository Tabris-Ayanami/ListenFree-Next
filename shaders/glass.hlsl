Texture2D<float4> scene : register(t0);
SamplerState bilinearClamp : register(s0);
cbuffer Layout : register(b0) {
    float2 surfaceSize;
    float dpi;
    float textLimit;
    float4 sidebar;
    float4 island;
    float4 titleArea;
    float4 timeArea;
};
float4 VS(uint id : SV_VertexID) : SV_Position {
    return float4(id==1 ? 3.0 : -1.0, id==2 ? -3.0 : 1.0, 0.0, 1.0);
}
float roundedDistance(float2 p, float4 rect, float radius) {
    float2 halfExtent=(rect.zw-rect.xy)*0.5;
    float2 q=abs(p-(rect.xy+halfExtent))-halfExtent+radius;
    return length(max(q,0.0))+min(max(q.x,q.y),0.0)-radius;
}
float3 readScene(float2 pixel) {
    return scene.SampleLevel(bilinearClamp,pixel/surfaceSize,0).rgb;
}
float boxDistanceOutside(float2 p, float4 rect) {
    return max(max(rect.x-p.x,p.x-rect.z),max(rect.y-p.y,p.y-rect.w));
}
float3 protectText(float3 srgb, float2 p) {
    float d=min(boxDistanceOutside(p,titleArea),boxDistanceOutside(p,timeArea));
    if (d>=6*dpi) return srgb;
    float3 v=saturate(srgb);
    float3 linearRgb=lerp(v/12.92,pow((v+0.055)/1.055,2.4),step(0.04045,v));
    float lum=dot(linearRgb,float3(.2126,.7152,.0722));
    if (lum<=textLimit) return srgb;
    float feather=1-smoothstep(0,6*dpi,d);
    linearRgb*=lerp(1,textLimit/lum,feather);
    return saturate(lerp(linearRgb*12.92,1.055*pow(linearRgb,1.0/2.4)-0.055,step(0.0031308,linearRgb)));
}
float4 PS(float4 vertex : SV_Position) : SV_Target {
    float2 p=vertex.xy;
    float ds=roundedDistance(p,sidebar,22*dpi);
    float di=roundedDistance(p,island,24*dpi);
    float d=min(ds,di);
    float3 base=readScene(p);
    float alpha=1-smoothstep(-0.65,0.65,d);
    base*=1-0.22*exp(-max(d,0.0)/(6*dpi))*(1-alpha);
    if (alpha<=0) return float4(protectText(base,p),1);
    float4 rect=ds<di ? sidebar : island;
    float rad=(ds<di ? 22 : 24)*dpi;
    float2 normal=float2(roundedDistance(p+float2(1,0),rect,rad)-roundedDistance(p-float2(1,0),rect,rad),
                         roundedDistance(p+float2(0,1),rect,rad)-roundedDistance(p-float2(0,1),rect,rad))*0.5;
    float bevel=1-smoothstep(0,19*dpi,-d);
    float2 refracted=p-normal*(3+10*bevel)*bevel*dpi;
    float r=5*dpi;
    float3 color=readScene(refracted)*0.28;
    color+=(readScene(refracted+float2(r,0))+readScene(refracted-float2(r,0))+
            readScene(refracted+float2(0,r))+readScene(refracted-float2(0,r)))*0.12;
    color+=(readScene(refracted+float2(r,r))+readScene(refracted-float2(r,r))+
            readScene(refracted+float2(r,-r))+readScene(refracted+float2(-r,r)))*0.06;
    float luma=dot(color,float3(.2126,.7152,.0722));
    color=lerp(color,float3(.065,.077,.105),0.44+0.26*smoothstep(.25,.8,luma));
    float spec=exp(-abs(d+1.4*dpi)/(1.3*dpi))*(0.12+0.23*saturate(-normal.y));
    color=lerp(color,float3(.78,.86,1),spec);
    return float4(protectText(lerp(base,color,alpha),p),1);
}
