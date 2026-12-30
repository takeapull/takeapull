// The rider with bike and trainer in the light of a studio: where every vertex is, and how bright a surface. `style.rs`
// has the colours.
struct Frame {
    camera: mat4x4f,
    sun: mat4x4f,
    eye: vec4f, // towards the camera; metres of a pixel
    light: vec4f,
    // Shares of the looks of a rider (looks.rs), eight each: of the trunk, the right hand and the left hand.
    looks: array<array<vec4f,2>,3>,
    skin: array<mat4x4f,240>,
}
const LOOKS = 7u;
@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var depth: texture_depth_2d;
@group(0) @binding(2) var compare: sampler_comparison;
// Place and normal at rest for each look, one after the other.
@group(0) @binding(3) var table: texture_2d<f32>;
struct Mesh {
    @location(0) pos: vec3f,
    @location(1) normal: vec3f,
    @location(2) surface: vec4f,
    @location(3) paint: vec4f,
    @location(4) joints: vec4u,
    @location(5) weights: vec4f,
    @location(6) shade_a: vec4f,
    @location(7) shade_b: vec4f,
    @location(8) goes_with: vec4f,
    @location(9) row: vec2u,
}
fn skin(v:Mesh) -> mat4x4f {
    return frame.skin[v.joints.x]*v.weights.x + frame.skin[v.joints.y]*v.weights.y
         + frame.skin[v.joints.z]*v.weights.z + frame.skin[v.joints.w]*v.weights.w;
}
struct Shape {
    pos: vec3f,
    normal: vec3f,
}
// What the bones move: for a hand and the point of an elbow a mix of the looks.
fn shape(v:Mesh) -> Shape {
    if v.row.x == 0u { return Shape(v.pos,v.normal); }
    let beside = textureDimensions(table).x/(2u*LOOKS);
    let at = vec2u(v.row.x%beside*2u*LOOKS, v.row.x/beside);
    var out = Shape(vec3f(0.),vec3f(0.));
    for(var look = 0u; look < LOOKS; look++) {
        let share = frame.looks[v.row.y][look/4u][look%4u];
        if share > 0. {
            out.pos += share*textureLoad(table,at+vec2u(2u*look,0u),0).xyz;
            out.normal += share*textureLoad(table,at+vec2u(2u*look+1u,0u),0).xyz;
        }
    }
    out.normal = normalize(out.normal);
    return out;
}
// How much light the body, the bike and the clothes leave to each other.
fn contact_shade(v:Mesh) -> f32 {
    let shares = v.goes_with.x*mat2x4f(frame.looks[0][0],frame.looks[0][1])
               + v.goes_with.y*mat2x4f(frame.looks[1][0],frame.looks[1][1])
               + v.goes_with.z*mat2x4f(frame.looks[2][0],frame.looks[2][1]);
    return dot(shares[0],v.shade_a) + dot(shares[1],v.shade_b);
}
@vertex fn shadow(v:Mesh) -> @builtin(position) vec4f {
    return frame.sun * (skin(v) * vec4f(shape(v).pos,1.));
}
struct Drawing {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) shade: f32,                        // how much light the things around leave
    @location(3) @interpolate(flat) paint: vec4f,   // linear colour, number for the contours
    @location(4) @interpolate(flat) surface: vec3f, // roughness, metal, gloss
}
@vertex fn place(v:Mesh) -> Drawing {
    let rest = shape(v);
    let matrix = skin(v);
    // a spoke is never thinner than a pixel, or it falls into dashes
    let missing = select(0.,max(0.,.5*frame.eye.w-v.surface.w),v.surface.w > 0.);
    let p = matrix * vec4f(rest.pos+rest.normal*missing,1.);
    var out: Drawing;
    out.clip = frame.camera * p;
    out.world = p.xyz;
    out.normal = (matrix * vec4f(rest.normal,0.)).xyz;
    out.shade = contact_shade(v);
    out.paint = vec4f(pow(v.paint.rgb,vec3f(2.2)),v.paint.a);
    out.surface = v.surface.xyz;
    return out;
}
fn visibility(p:vec3f) -> f32 {
    let sun = frame.sun * vec4f(p,1.);
    let uv = sun.xy * vec2f(.5,-.5)+.5;
    let texel = 1./vec2f(textureDimensions(depth));
    var sum = 0.;
    for(var x = -1; x <= 1; x++) {
        for(var y = -1; y <= 1; y++) {
            sum += textureSampleCompareLevel(depth,compare,uv+vec2f(f32(x),f32(y))*texel, sun.z-.0004);
        }
    }
    return sum / 9.;
}
// Soft key, two studio strips and a diffuse bounce from below.
fn lit(f: Drawing) -> vec3f {
    let color = f.paint.rgb;
    let n = normalize(f.normal);
    let l = frame.light.xyz;
    let v = frame.eye.xyz;
    let r = reflect(-v,n);
    let nv = clamp(dot(n,v),0.,1.);
    let rough = clamp(f.surface.x,.1,1.);
    let metal = f.surface.y;
    let gloss = f.surface.z;
    let nl = dot(n,l);
    let vis = visibility(f.world+n*.00036);
    let wrap = max(0.,(nl+.28)/1.28);
    let soft = .076 + .126*(n.y+.5) + .034*max(n.z,0.);
    let key = wrap*(.08+.68*vis);
    let fill = .145*max(0.,dot(n,normalize(vec3f(.7,-.5,.4))));
    let sky = pow(max(0.,dot(r,normalize(vec3f(.15,.83,-.35)))), 4.+12.*(1.-rough));
    let strip = pow(max(0.,dot(r,normalize(vec3f(.82,.1,-.38)))), 3.+28.*(1.-rough));
    let highlight = pow(max(0.,dot(r,l)), 2.+30.*(1.-rough))*vis;
    let grazing = pow(1.-nv,3.);
    let specular = (1.1*sky+.85*strip+highlight) * (1.-.72*rough);
    let base = color * (soft + key + fill) * (1.-.42*metal);
    let coating = mix(vec3f(.15),color+.45,metal)*gloss;
    var lit = base + coating*specular + (.08+.32*max(0.,n.y)) * grazing*gloss;
    if f.paint.a*255. > 63.5 { // bike and trainer
        // Narrow overhead reflections distinguish lacquer, metal and rubber.
        let box = pow(max(0.,dot(r,normalize(vec3f(-.52,.82,-.26)))), 26.);
        let window = pow(max(0.,dot(r,normalize(vec3f(.58,.68,.44)))), 14.);
        let front = max(0.,dot(n,normalize(vec3f(.73,.65,.36))));
        lit += coating*(box*1.35+window*.72)*pow(1.-rough,1.65);
        lit += color * (.055 + .31*front) * (.8+.2*vis);
        lit += (.02+.12*max(0.,n.y))*grazing*gloss;
    }
    lit *= f.shade;
    let rgb = pow(max(lit/(.96+.19*lit),vec3f(0.)),vec3f(1./2.2));
    return rgb*vec3f(.985,.985,1.);
}
// The colour, and in alpha the number of the part, by which `contour.wgsl` finds the contours.
@fragment fn draw(f: Drawing) -> @location(0) vec4f {
    return vec4f(lit(f),f.paint.a);
}
