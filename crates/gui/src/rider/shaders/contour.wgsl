// The second pass puts the samples of a pixel together and draws the contours: wherever two things meet that lie one
// behind the other, or that are two parts of the bike. What comes out has its alpha multiplied in. `style.rs` has the
// numbers.
struct Look {
    contour: vec4f, // colour and strength of the contours of the person
    bike: vec4f,    // the same of bike and trainer
    edges: vec4f,   // width and least step in depth of a contour, of the person and of the bike
    rest: vec4f,    // how much of a contour hair has; metres for the whole range of depth
}
@group(0) @binding(0) var<uniform> style: Look;
@group(0) @binding(1) var colors: texture_multisampled_2d<f32>;
@group(0) @binding(2) var depths: texture_depth_multisampled_2d;

@vertex fn whole(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(f32(i&1u)*4.-1.,f32(i>>1u)*4.-1.,0.,1.);
}
const SPOTS = array<vec2f,4>(vec2f(-.125,-.375),vec2f(.375,-.125),vec2f(-.375,.125),vec2f(.125,.375));

// The strength of a line through the border between two sorts of samples, by the share of the one sort within `reach`.
fn border(share: f32, width: f32, reach: f32) -> f32 {
    // where all samples are alike nothing of the line may be left, or it lies like a veil over the body
    let far = (.5-min(share,1.-share))*max(reach*1.7,width+1.);
    return 1.-smoothstep(.5*width-.5,.5*width+.5,far);
}
@fragment fn compose(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let here = vec2i(at.xy);
    let last = vec2i(textureDimensions(colors))-1;
    var inside = vec4f(0.);
    for(var s = 0; s < 4; s++) {
        let c = textureLoad(colors,here,s);
        if c.a > 0. { inside += vec4f(c.rgb,1.); }
    }
    inside *= .25;
    let reach = .5*style.edges.x+.6;
    let r = i32(ceil(reach-.375));
    // most places lie inside a surface or on the empty stage: one sample of each neighbour tells
    let one = textureLoad(colors,here,0).a;
    var alike = true;
    var span = vec2f(1e9,-1e9);
    for(var y = -r; y <= r && alike; y++) { for(var x = -r; x <= r; x++) {
        let q = clamp(here+vec2i(x,y),vec2i(0),last);
        let s = (x+2*y+16)&3;
        alike = alike && textureLoad(colors,q,s).a == one;
        if one > 0. {
            let z = textureLoad(depths,q,s)*style.rest.y;
            span = vec2f(min(span.x,z),max(span.y,z));
        }
    } }
    let step = select(style.edges.w,style.edges.y,one*255. < 63.5);
    if alike && span.y-span.x <= step { return inside; }
    // who is there
    var all = 0.;
    var person = 0.;
    var bike = 0.;
    var shell = 0.;
    var hair = 0.;
    var first = -1;
    var same = 0.;
    var near = vec2f(1e9);
    var deep = vec2f(-1e9);
    for(var y = -r; y <= r; y++) { for(var x = -r; x <= r; x++) {
        let q = clamp(here+vec2i(x,y),vec2i(0),last);
        for(var s = 0; s < 4; s++) {
            let w = 1.-smoothstep(reach-.6,reach+.6,length(vec2f(f32(x),f32(y))+SPOTS[s]));
            if w <= 0. { continue; }
            let part = i32(textureLoad(colors,q,s).a*255.+.5);
            // the chain is a line itself and makes none
            if part == 255 { continue; }
            all += w;
            if part == 0 { continue; }
            let z = textureLoad(depths,q,s)*style.rest.y;
            if part < 64 {
                person += w;
                if part >= 32 { shell += w; } else if part >= 16 { hair += w; }
                near.x = min(near.x,z); deep.x = max(deep.x,z);
            } else {
                bike += w;
                if first < 0 { first = part; }
                if part == first { same += w; }
                near.y = min(near.y,z); deep.y = max(deep.y,z);
            }
        }
    } }
    if person+bike == 0. { return inside; }
    // steps in depth: the samples fall into two groups with a gap between them
    let middle = .5*(near+deep);
    let steps = deep-near > style.edges.yw;
    var gap = vec4f(-1e9,1e9,-1e9,1e9);
    var front = vec2f(0.);
    if any(steps) {
        for(var y = -r; y <= r; y++) { for(var x = -r; x <= r; x++) {
            let q = clamp(here+vec2i(x,y),vec2i(0),last);
            for(var s = 0; s < 4; s++) {
                let w = 1.-smoothstep(reach-.6,reach+.6,length(vec2f(f32(x),f32(y))+SPOTS[s]));
                if w <= 0. { continue; }
                let part = i32(textureLoad(colors,q,s).a*255.+.5);
                if part == 0 || part == 255 { continue; }
                let z = textureLoad(depths,q,s)*style.rest.y;
                if part < 64 {
                    if z < middle.x { gap.x = max(gap.x,z); front.x += w; } else { gap.y = min(gap.y,z); }
                } else {
                    if z < middle.y { gap.z = max(gap.z,z); front.y += w; } else { gap.w = min(gap.w,z); }
                }
            }
        } }
    }
    var line = 0.;
    if person > 0. {
        // what stands before the person has a contour of its own
        let mine = near.x < near.y || bike < .02*all;
        line = select(border((person+bike)/all,style.edges.x,reach),border(person/all,style.edges.x,reach),mine);
        line = max(line,border(shell/person,style.edges.x,reach)*person/all);
        if steps.x && gap.y-gap.x > style.edges.y {
            line = max(line,border(front.x/person,style.edges.x,reach));
        }
        line *= 1.-(1.-style.rest.x)*hair/person;
        // what goes on behind the bike has it only as far as it is seen, or it lights up in the holes of a chainring
        if !mine { line *= 1.-bike/all; }
    }
    var thin = 0.;
    if bike > 0. {
        thin = border((bike+person)/max(all,1e-6),style.edges.z,reach);
        if same > 0. { thin = max(thin,border(same/(bike+person),style.edges.z,reach)); }
        if steps.y && gap.w-gap.z > style.edges.w {
            thin = max(thin,border(front.y/bike,style.edges.z,reach));
        }
    }
    // light over what is there, and over the empty stage
    var out = inside;
    out = mix(out,vec4f(style.bike.rgb,1.),thin*style.bike.a);
    out = mix(out,vec4f(style.contour.rgb,1.),line*style.contour.a);
    return out;
}
