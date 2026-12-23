// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: MIT

// cSpell: ignore coaming dpdx dpdy Heitz Smith's

// High quality's cars, see `car_detail.rs`. This follows `shader.wgsl`, and shares its
// globals and shadows.
//
// The livery and the materials' patterns come from each point's place on the car, so they
// stay sharp whatever the mesh. The surroundings that glossy surfaces reflect are computed
// too: the sky, the mountains, trees, the road with its barriers, and tunnel lights, all
// placed in the world, so the reflections pass over the car as it drives.

const PAINT: i32 = 0;
const CARBON: i32 = 1;
const METAL: i32 = 2;
const RUBBER: i32 = 3;
const GLASS: i32 = 4;
const HELMET: i32 = 6;
const COVER: i32 = 7;
const WING: i32 = 8;

const PI: f32 = 3.14159265;

struct CarVarying {
    @builtin(position) clip: vec4<f32>,
    // The place and normal on the car, or on the wheel of radius and width 1.
    @location(0) place: vec3<f32>,
    @location(1) place_normal: vec3<f32>,
    @location(2) world: vec3<f32>,
    @location(3) normal: vec3<f32>,
    @location(4) color: vec3<f32>,
    // How much of its surroundings the point sees past the car itself.
    @location(5) open: f32,
    @location(6) @interpolate(flat) surface: i32,
    // rgb: the team color; a: the daylight, less in tunnels, plus twice the wheel's blur in
    // eighths.
    @location(7) @interpolate(flat) tint: vec4<f32>,
    // xyz: the car's right side; w: its number among the cars.
    @location(8) @interpolate(flat) right: vec4<f32>,
}

@vertex
fn vs_car(
    @location(0) p: vec3<f32>,
    @location(1) n: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec3<f32>,
    @location(4) i0: vec4<f32>,
    @location(5) i1: vec4<f32>,
    @location(6) i2: vec4<f32>,
    @location(7) i3: vec4<f32>,
    @location(8) tint: vec4<f32>,
    @builtin(instance_index) instance: u32,
) -> CarVarying {
    let q = i0.xyz * p.x + i1.xyz * p.y + i2.xyz * p.z + i3.xyz;
    let model = object.model;
    let m = object.model_view;
    let view = m[0].xyz * q.x + m[1].xyz * q.y + m[2].xyz * q.z + m[3].xyz;
    let projection = globals.projection;
    var out: CarVarying;
    out.clip = vec4<f32>(view.xy * projection.xy, view.z * projection.z + projection.w, -view.z);
    out.place = p;
    out.place_normal = n;
    out.world = model[0].xyz * q.x + model[1].xyz * q.y + model[2].xyz * q.z + model[3].xyz;
    let r = i0.xyz * n.x + i1.xyz * n.y + i2.xyz * n.z;
    out.normal = model[0].xyz * r.x + model[1].xyz * r.y + model[2].xyz * r.z;
    out.color = color;
    out.open = uv.x;
    out.surface = i32(uv.y + 0.5);
    out.tint = tint;
    out.right = vec4<f32>(normalize(i0.xyz), f32(instance));
    return out;
}

fn hash(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(0.1031, 0.1030));
    let r = q + dot(q, q.yx + 33.33);
    return fract((r.x + r.y) * r.x);
}

// How far a road's barrier is from the middle of the road.
const BARRIER: f32 = 6.3;

// The light from the surroundings of `world` in `direction`, blurred by `roughness`.
// `height` is how far `world` is above the road, `along` the direction of the road, and
// `daylight` 1 in the open and 0 in a tunnel.
fn surroundings(
    world: vec3<f32>,
    direction: vec3<f32>,
    height: f32,
    along: vec3<f32>,
    daylight: f32,
    roughness: f32,
) -> vec3<f32> {
    let level = max(length(direction.xz), 1e-3);
    let rise = direction.y / level;
    let soft = 0.01 + roughness * 0.6;

    // The sky as in `sky` in `world.rs`, a little brighter around the sun.
    let to_sun = globals.sun_direction.xyz;
    var sky = mix(vec3<f32>(0.77, 0.32, 0.19), vec3<f32>(0.32, 0.195, 0.35), smoothstep(0.0, 0.11, rise));
    sky = mix(sky, vec3<f32>(0.075, 0.09, 0.28), smoothstep(0.08, 0.28, rise));
    sky = mix(sky, vec3<f32>(0.012, 0.018, 0.06), smoothstep(0.24, 0.9, rise));
    let towards = max(dot(direction.xz / level, normalize(to_sun.xz)), 0.0);
    sky *= 1.0 + 0.9 * towards * towards * towards * clamp(1.0 - rise / 0.7, 0.0, 1.0);
    let sun = max(dot(direction, to_sun), 0.0);
    sky += globals.sun_color.rgb * (0.35 * pow(sun, 24.0) + 1.2 * pow(sun, 220.0));

    // As bright as the camera sees it, the sky hardly shows on dark paint.
    sky *= 1.6;

    // The mountains, and trees about 40 m away.
    let angle = atan2(direction.z, direction.x);
    let ridge = 0.06 + 0.03 * sin(angle * 3.0) + 0.012 * sin(angle * 7.0);
    let mountains = vec3<f32>(0.13, 0.06, 0.055);
    var color = mix(sky, mountains, 1.0 - smoothstep(ridge - soft, ridge + soft, rise));
    let there = (world.xz + direction.xz / level * 40.0) * 0.16;
    let cell = floor(there);
    let part = smoothstep(vec2<f32>(0.0), vec2<f32>(1.0), fract(there));
    let trees = mix(
        mix(hash(cell), hash(cell + vec2<f32>(1.0, 0.0)), part.x),
        mix(hash(cell + vec2<f32>(0.0, 1.0)), hash(cell + vec2<f32>(1.0, 1.0)), part.x),
        part.y,
    );
    let crown = max(trees - 0.45, 0.0) * 0.5;
    let foliage = (1.0 - smoothstep(crown - soft, crown + soft * 0.5, rise)) * step(0.001, crown);
    color = mix(color, vec3<f32>(0.018, 0.028, 0.012), foliage * (1.0 - roughness));

    // The road, and the grass far away.
    let road = vec3<f32>(0.055, 0.044, 0.038);
    let grass = vec3<f32>(0.05, 0.07, 0.025);
    let across = dot(direction, cross(along, vec3<f32>(0.0, 1.0, 0.0)));
    let to_barrier = BARRIER / max(abs(across), 1e-3);
    let below = 1.0 - smoothstep(-soft, soft, rise);
    color = mix(color, mix(grass, road, 0.7), below);

    // The barriers beside the road, with their blue bands, 4 m each.
    let hit = height + direction.y * to_barrier;
    let on_barrier = smoothstep(-0.05 - soft, 0.05, hit) * (1.0 - smoothstep(0.95, 1.0 + soft * 2.0, hit));
    let stretch = dot(world + direction * to_barrier, along);
    let along_barrier = fract(stretch / 4.0);
    let band = smoothstep(0.3, 0.34, hit) * (1.0 - smoothstep(0.66, 0.7, hit))
        * smoothstep(0.0, 0.03, along_barrier) * (1.0 - smoothstep(0.95, 0.98, along_barrier));
    let barrier = mix(vec3<f32>(0.17, 0.15, 0.15), vec3<f32>(0.02, 0.1, 0.34), band * (1.0 - roughness));
    color = mix(color, barrier, on_barrier * smoothstep(0.1, 0.3, abs(across)));

    // In a tunnel, the walls with their blue strips, and the lamps across the ceiling.
    let to_ceiling = (6.44 - height) / max(direction.y, 1e-3);
    let ceiling = world + direction * to_ceiling;
    let beside = abs(across * to_ceiling);
    let from_lamp = abs(fract(dot(ceiling, along) / 7.0) - 0.5) * 7.0;
    let lamp = (1.0 - smoothstep(1.2, 1.4 + roughness * 3.0, beside))
        * (1.0 - smoothstep(0.3, 0.45 + roughness * 3.0, from_lamp)) * step(0.02, direction.y);
    let from_strip = abs(hit - 1.0);
    let on_strip = (1.0 - smoothstep(0.05, 0.09 + roughness * 1.5, from_strip))
        * (1.0 - smoothstep(0.38, 0.42, abs(fract(stretch / 7.0) - 0.5)));
    let sharp = 1.0 - roughness;
    let tunnel = mix(vec3<f32>(0.055, 0.046, 0.04), vec3<f32>(0.13, 0.125, 0.12), smoothstep(-0.1, 0.1, rise))
        + vec3<f32>(2.4, 1.6, 0.8) * lamp * sharp
        + vec3<f32>(0.06, 1.1, 1.6) * on_strip * sharp * smoothstep(0.1, 0.3, abs(across));
    return mix(tunnel, color, daylight);
}

// The specular light a surface of `alpha`, its roughness squared, reflects towards the
// viewer: GGX with Heitz's joint Smith term, times the light's angle.
fn glint(n_dot_h: f32, n_dot_v: f32, n_dot_l: f32, alpha: f32) -> f32 {
    let a2 = alpha * alpha;
    let d = n_dot_h * n_dot_h * (a2 - 1.0) + 1.0;
    let v = n_dot_l * sqrt(n_dot_v * n_dot_v * (1.0 - a2) + a2);
    let l = n_dot_v * sqrt(n_dot_l * n_dot_l * (1.0 - a2) + a2);
    // The lights' colors are over pi already.
    return a2 / (d * d) * 0.5 / max(v + l, 1e-4) * n_dot_l;
}

// How much of the reflections reach a point that sees the share `open` of its surroundings.
fn open_reflection(n_dot_v: f32, open: f32, roughness: f32) -> f32 {
    return clamp(pow(n_dot_v + open, exp2(-16.0 * roughness - 1.0)) - 1.0 + open, 0.0, 1.0);
}

// 1 on the inner side of an edge at 0, smoothed over a pixel.
fn edge(distance: f32, pixel: f32) -> f32 {
    return clamp(0.5 - distance / max(pixel, 1e-5), 0.0, 1.0);
}

@fragment
fn fs_car(in: CarVarying) -> @location(0) vec4<f32> {
    let p = in.place;
    let pixel_x = dpdx(p);
    let pixel_y = dpdy(p);
    let pixel = length(abs(pixel_x) + abs(pixel_y));
    let geometric = normalize(in.normal);
    // Curved surfaces far away vary within a pixel, which makes their reflections rougher.
    let bend_x = dpdx(geometric);
    let bend_y = dpdy(geometric);
    let bend = min(0.5 * (dot(bend_x, bend_x) + dot(bend_y, bend_y)), 0.18);

    let team = in.tint.rgb;
    let blur = floor(in.tint.a / 2.0) / 8.0;
    let light_share = in.tint.a - blur * 16.0;
    // From 1 in the open to 0 in a tunnel, see `place_cars` in `world.rs`.
    let daylight = clamp((light_share - 0.45) / 0.55, 0.0, 1.0);
    let place_normal = normalize(in.place_normal);
    let side = sign(p.x);

    var surface = in.surface;
    var albedo = in.color;
    var roughness = 0.5;
    var metalness = 0.0;
    var coat = 0.0;
    // How much a rough surface still reflects.
    var sheen = 1.0;
    let white = vec3<f32>(0.78, 0.8, 0.84);
    let black = vec3<f32>(0.012, 0.013, 0.016);

    // The cockpit's inside, as `in_cockpit` in `car_detail.rs`.
    let opening = pow(abs(p.xz - vec2<f32>(0.0, -0.02)) / vec2<f32>(0.235, 0.42), vec2<f32>(2.6));
    let in_cockpit = surface == PAINT && opening.x + opening.y < 1.0 && p.y > 0.38 && p.y < 0.72;

    // One decal per point: its middle and size in the texture, and where the point is on it.
    var decal = vec2<f32>(-1.0);
    var decal_middle = vec2<f32>(0.0);
    var decal_size = vec2<f32>(1.0);
    var decal_x = vec2<f32>(0.0);
    var decal_y = vec2<f32>(0.0);
    let number_middle = vec2<f32>(100.0 + 200.0 * in.right.w, 240.0);

    if surface == PAINT || surface == WING {
        surface = PAINT;
        roughness = 0.42;
        metalness = 0.5;
        coat = 1.0;
        albedo = team;
        // Slashes that end the team color towards the tail, and bare carbon low on the sides.
        let slant = p.z + (p.y - 0.4) * 0.9;
        var carbon_share = 0.0;
        var white_share = 0.0;
        if p.z > -1.0 && p.z < 1.7 && abs(p.x) < 0.75 {
            carbon_share = max(
                edge(1.12 - slant, pixel * 1.3),
                edge(0.98 - slant, pixel * 1.3) * edge(slant - 1.05, pixel * 1.3),
            );
            white_share = edge(0.9 - slant, pixel * 1.3) * edge(slant - 0.945, pixel * 1.3);
            let low = p.y - 0.235 - 0.04 * smoothstep(-0.6, 0.9, p.z);
            carbon_share = max(carbon_share, edge(low, pixel));
        }
        // The white tip of the nose.
        if in.surface != WING {
            white_share = max(white_share, edge(p.z + 2.2 - 0.25 * abs(p.x), pixel));
        }
        // The wings: white stripes on the front one, dark lower halves on the rear one's
        // plates.
        if p.z < -1.85 && abs(p.x) > 0.4 {
            white_share = edge(0.8 - abs(p.x), pixel) * edge(abs(p.x) - 0.835, pixel);
            let plate = edge(0.85 - abs(p.x), pixel);
            carbon_share = plate * edge(p.y - 0.15 - (p.z + 2.47) * 0.12, pixel);
        }
        if p.z > 1.69 && abs(p.x) > 0.75 {
            let sweep = p.y - 0.8 - (p.z - 1.7) * 0.4;
            carbon_share = edge(sweep, pixel);
            white_share = edge(sweep - 0.03, pixel) * edge(-sweep, pixel);
        }
        albedo = mix(albedo, white, white_share);
        metalness *= 1.0 - white_share;
        if carbon_share > 0.5 {
            surface = CARBON;
            albedo = vec3<f32>(0.012, 0.013, 0.016);
        }
        // The seams between the body's parts.
        let seams = min(abs(p.z + 1.02), min(abs(p.z - 0.62) + step(0.6, abs(p.x)), abs(p.z + 1.9)));
        if abs(p.x) < 0.72 && p.z < 1.0 {
            albedo *= 1.0 - 0.75 * (1.0 - smoothstep(0.0015, 0.003 + pixel, seams)) * (0.004 / (0.004 + pixel));
        }

        // The number on the nose, read from the front, and on the fin, and the logo on the
        // sidepods.
        if place_normal.y > 0.5 && p.z < -0.9 && p.z > -1.9 && abs(p.x) < 0.25 {
            decal_middle = number_middle;
            decal_size = vec2<f32>(192.0);
            let size = 0.23;
            decal = vec2<f32>(-p.x, p.z + 1.33) / size;
            decal.y = -decal.y;
            decal_x = vec2<f32>(-pixel_x.x, -pixel_x.z) / size;
            decal_y = vec2<f32>(-pixel_y.x, -pixel_y.z) / size;
        } else if abs(p.x) < 0.01 && p.z > 0.9 {
            decal_middle = number_middle;
            decal_size = vec2<f32>(192.0);
            let size = 0.24;
            let facing = -sign(place_normal.x);
            decal = vec2<f32>(facing * (p.z - 1.36), 0.865 - p.y) / size;
            decal_x = vec2<f32>(facing * pixel_x.z, -pixel_x.y) / size;
            decal_y = vec2<f32>(facing * pixel_y.z, -pixel_y.y) / size;
        }
    }
    if surface == CARBON {
        coat = 1.0;
        roughness = 0.45;
        metalness = 0.0;
        // The logo on the back and the front of the rear wing's flap.
        if p.z > 2.08 && p.y > 1.0 && abs(p.x) < 0.7 {
            decal_middle = vec2<f32>(227.5, 79.0);
            decal_size = vec2<f32>(440.0, 140.0);
            let size = vec2<f32>(0.52, 0.52 * 140.0 / 440.0);
            let facing = select(-1.0, 1.0, place_normal.z > 0.0);
            decal = vec2<f32>(facing * p.x, 1.135 - p.y) / size;
            decal_x = vec2<f32>(facing * pixel_x.x, -pixel_x.y) / size;
            decal_y = vec2<f32>(facing * pixel_y.x, -pixel_y.y) / size;
        }
    }

    // A wheel's angle and radius.
    let radius = length(p.xz);
    let angle = atan2(p.z, p.x);
    if in.surface == RUBBER {
        roughness = 0.75;
        sheen = 0.45;
        // Grayer where the tread touches the road.
        let tread = smoothstep(0.985, 1.0, radius);
        albedo = mix(albedo, vec3<f32>(0.016, 0.019, 0.026), tread);
        sheen = mix(sheen, 0.2, tread);
        roughness = mix(roughness, 0.9, tread);
        // The lettering, twice around, between two arcs in the tire's color.
        let turn = fract(angle / PI + 0.25) - 0.5;
        let ring = smoothstep(0.86, 0.864, radius) * (1.0 - smoothstep(0.885, 0.889, radius));
        let arc = ring * step(0.17, abs(turn));
        let average = ring * 0.66;
        albedo = mix(albedo, vec3<f32>(0.75, 0.52, 0.04), mix(arc, average, smoothstep(0.1, 0.5, blur)));
        if abs(p.y) > 0.44 && abs(turn) < 0.17 && radius < 0.95 {
            decal_middle = vec2<f32>(24.0 + 206.0, 416.0);
            decal_size = vec2<f32>(440.0, 116.0);
            let reads = sign(p.y);
            let size = vec2<f32>(0.62, 0.62 * 116.0 / 440.0);
            decal = vec2<f32>(reads * turn * PI * 0.83, 0.835 - radius) / size;
            decal_x = vec2<f32>(length(pixel_x) / size.x, 0.0);
            decal_y = vec2<f32>(0.0, length(pixel_y) / size.y);
        }
    } else if in.surface == COVER {
        roughness = 0.4;
        metalness = 0.6;
        coat = 0.4;
        // Slots, and a mark in the team color that shows the wheel turning.
        let spoke = fract(angle / (2.0 * PI) * 10.0);
        let width = pixel / max(radius, 0.1) * 10.0 / (2.0 * PI);
        let open = smoothstep(0.24, 0.26, radius) * (1.0 - smoothstep(0.52, 0.54, radius));
        let slot = edge(abs(spoke - 0.5 + (radius - 0.4) * 0.8) - 0.16, width) * open;
        let slots = mix(slot, 0.32 * open, smoothstep(0.1, 0.6, blur));
        albedo = mix(albedo, black * 0.3, slots);
        coat *= 1.0 - slots;
        let mark = smoothstep(0.565, 0.57, radius) * (1.0 - smoothstep(0.592, 0.597, radius));
        albedo = mix(albedo, team, mark * mix(step(0.5, fract(spoke + 0.25)), 0.5, smoothstep(0.1, 0.6, blur)));
    } else if in.surface == METAL {
        metalness = 1.0;
        roughness = 0.28;
    } else if in.surface == GLASS {
        roughness = 0.3;
        coat = 1.0;
    } else if in.surface == HELMET {
        coat = 1.0;
        roughness = 0.4;
        albedo = white;
        let h = p - vec3<f32>(0.0, 0.785, 0.02);
        albedo = mix(albedo, team, edge(abs(abs(h.x) - 0.045) - 0.02, pixel));
        albedo = mix(albedo, team, edge(h.y + 0.045 + h.z * 0.3, pixel));
        // The visor.
        let visor = max(abs(h.y - 0.02 + h.z * 0.12) - 0.038, h.z + 0.02 + abs(h.x) * 0.2);
        albedo = mix(albedo, black, edge(visor - 0.007, pixel));
        roughness = mix(roughness, 0.15, edge(visor, pixel));
    } else if in.surface > GLASS {
        roughness = 0.8;
        sheen = 0.35;
    }
    if in_cockpit {
        albedo = black;
        coat = 0.0;
        roughness = 0.9;
        metalness = 0.0;
    }

    let on_decal = all(abs(decal) < vec2<f32>(0.5)) && !in_cockpit;
    let atlas = vec2<f32>(1024.0, 512.0);
    let texel = textureSampleGrad(
        color_texture,
        color_sampler,
        (decal_middle + decal * decal_size) / atlas,
        decal_x * decal_size / atlas,
        decal_y * decal_size / atlas,
    );
    var decal_share = select(0.0, texel.a, on_decal);
    if in.surface == RUBBER {
        decal_share *= 1.0 - smoothstep(0.05, 0.3, blur);
    }
    let decal_color = select(texel.rgb * 0.85, vec3<f32>(0.5), in.surface == RUBBER);
    albedo = mix(albedo, decal_color, decal_share);
    metalness *= 1.0 - decal_share;

    let to_camera = globals.camera_position.xyz - in.world;
    let view = normalize(to_camera);
    var normal = geometric;
    let carbon = surface == CARBON;
    var weave = 0.0;
    if carbon {
        // A twill weave, on the side the surface faces most, until it's too fine to see.
        let facing = abs(place_normal);
        var cloth = select(p.xz, p.zy, facing.x > facing.y && facing.x > facing.z);
        cloth = select(cloth, p.xy, facing.z > facing.y && facing.z > facing.x);
        let threads = cloth / 0.008;
        let over = step(0.5, fract((floor(threads.x) + floor(threads.y)) / 4.0));
        let visible = 1.0 - smoothstep(0.15, 0.6, pixel / 0.008);
        weave = (over - 0.5) * visible;
        albedo *= 1.0 + weave * 0.8;
    }

    let n_dot_v = max(dot(normal, view), 1e-3);
    let open = in.open;
    let up = normal.y * 0.5 + 0.5;
    let below = vec3<f32>(0.075, 0.06, 0.05);
    // The sky, dimmed in a tunnel, where the lamps light the walls instead.
    var hemisphere = mix(below, globals.sky.rgb * 1.05, up) * light_share;
    hemisphere += vec3<f32>(0.14, 0.13, 0.12) * (1.0 - daylight);
    hemisphere *= open;
    let diffuse = albedo * (1.0 - metalness);
    let specular = mix(vec3<f32>(0.04), albedo, metalness) * sheen;
    let grazing = pow(1.0 - n_dot_v, 5.0);
    let alpha = clamp(sqrt(pow(roughness, 4.0) + bend), 0.02, 1.0);
    let coat_alpha = clamp(sqrt(0.0009 + bend), 0.03, 1.0);
    let coat_fresnel = 0.05 + 0.95 * grazing;

    let along = normalize(cross(vec3<f32>(0.0, 1.0, 0.0), in.right.xyz));
    let on_wheel = in.surface == RUBBER || in.surface == COVER;
    // On a wheel, the place's height is relative to the axle.
    let height = select(p.y, 0.36 + normal.y * 0.3, on_wheel);
    let reflected = reflect(-view, normal);
    let rough = sqrt(alpha);
    let base_fresnel = specular + (max(vec3<f32>((1.0 - roughness) * sheen), specular) - specular) * grazing;
    var color = hemisphere * diffuse;
    color += surroundings(in.world, reflected, height, along, daylight, rough) * base_fresnel
        * open_reflection(n_dot_v, open, roughness) * (1.0 - 0.6 * roughness);
    var coat_light = surroundings(in.world, reflected, height, along, daylight, sqrt(coat_alpha) * 0.4)
        * open_reflection(n_dot_v, open, 0.1);

    // Metal flakes in the paint, each a little tilted, that sparkle in the light.
    var flake_normal = normal;
    if surface == PAINT && metalness > 0.1 {
        let flakes = floor(p * 420.0);
        let tilt = vec3<f32>(
            hash(flakes.xy + flakes.z * 7.1),
            hash(flakes.yz + flakes.x * 5.3),
            hash(flakes.zx + flakes.y * 3.7),
        ) - 0.5;
        let visible = 1.0 - smoothstep(0.3, 1.5, pixel * 420.0);
        flake_normal = normalize(normal + tilt * 0.35 * visible);
    }

    let sunlit = sunlight_at(in.world, normal);
    let sun = globals.sun_direction.xyz;
    let sun_half = normalize(sun + view);
    let sun_angle = max(dot(normal, sun), 0.0);
    let incoming = globals.sun_color.rgb * sunlit;
    color += incoming * (diffuse * sun_angle
        + specular * glint(max(dot(flake_normal, sun_half), 0.0), n_dot_v, sun_angle, alpha));
    coat_light += incoming * glint(max(dot(normal, sun_half), 0.0), n_dot_v, sun_angle, coat_alpha);

    for (var i = 0; i < 5; i++) {
        let spot = globals.spots[i];
        let to_light = spot.position.xyz - in.world;
        let distance = length(to_light);
        let light = to_light / distance;
        let cone = smoothstep(spot.direction.w, spot.color.w, dot(light, spot.direction.xyz));
        let range = clamp(1.0 - pow(distance / spot.position.w, 4.0), 0.0, 1.0);
        let falloff = range * range / max(distance, 0.01) * cone * mix(0.4, 1.0, open);
        let angle_to_light = max(dot(normal, light), 0.0);
        let half_way = normalize(light + view);
        let spot_light = spot.color.rgb * falloff;
        color += spot_light * (diffuse * angle_to_light
            + specular * glint(max(dot(flake_normal, half_way), 0.0), n_dot_v, angle_to_light, alpha));
        coat_light += spot_light
            * glint(max(dot(normal, half_way), 0.0), n_dot_v, angle_to_light, max(coat_alpha, 0.06));
    }
    color = color * (1.0 - coat * coat_fresnel) + coat_light * coat * coat_fresnel;
    // The sun's glint would otherwise bloom over the whole car when the car is between them.
    let brightest = max(color.r, max(color.g, color.b));
    color *= min(1.0, (1.0 + max(brightest - 1.0, 0.0) * 0.12) / max(brightest, 1e-3));

    // The distance haze, as in `fs_lit_high`.
    let haze = 1.0 - exp(-max(length(to_camera) - 25.0, 0.0) * globals.horizon.w);
    let glow = pow(max(dot(-view, sun), 0.0), 8.0);
    let haze_color = globals.horizon.rgb + globals.sun_color.rgb * glow * 0.08;
    color = mix(color, haze_color * (0.3 + 0.7 * sunlit), haze * object.params.w);
    return vec4<f32>(color, 1.0);
}
