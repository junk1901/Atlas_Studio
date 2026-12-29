# SPDX-License-Identifier: GPL-3.0-or-later
"""Asset Studio가 Blender 안에서 실행하는 스크립트. 앱과는 job.json, progress.json, result.json으로만 이야기한다.

blender -b --factory-startup --disable-autoexec --offline-mode --python-exit-code 1
        -P run.py -- job.json
"""

import contextlib
import importlib
import json
import math
import os
import re
import sys
from pathlib import Path

import addon_utils
import bmesh
import bpy
import numpy
from mathutils import Matrix
from mathutils.kdtree import KDTree

SCHEMA = "asset-studio/blender-job@1"
FPS = (24, 25, 30, 50, 60, 120)
MAX_BLEND = 2 << 30
# 써 본 MPFB. 앞의 두 자리가 같은 더 새것도 받는다.
MPFB = (2, 0, 18)
# BLEND에서 앱의 창 배치와 저장한 곳을 적은 부분. 다른 컴퓨터의 경로가 있어도 열지 않는다.
NOT_CONTENT = {b"GLOB", b"REND", b"TEST", b"WM", b"WS", b"SR", b"SN"}
# `//`로 시작하는 것은 BLEND와 같은 폴더라는 뜻이라 뺀다. 이름이 짧으면 모양을 적은 숫자와 우연히 같아진다.
NETWORK = re.compile(rb"(?:\\\\|\\/|/\\)(?:\?\\UNC\\)?[\w.-]{3,}[\\/][\w$.-]{2,}")
PICTURE = (b"\x89PNG\r\n\x1a\n", b"\xff\xd8\xff", b"RIFF", b"\x76\x2f\x31\x01")


def load(path):
    """모델을 읽고, 함께 오지 않아 뺀 그림의 이름을 준다."""
    name, kind = str(path), path.suffix.lower()
    if kind == ".blend":
        return open_blend(path)
    if kind in (".gltf", ".glb"):
        done = bpy.ops.import_scene.gltf(filepath=name, disable_bone_shape=True)
    elif kind == ".fbx":
        done = bpy.ops.wm.fbx_import(filepath=name, anim_offset=0)
    elif kind == ".obj":
        done = bpy.ops.wm.obj_import(filepath=name)
    else:
        raise ValueError(f"읽지 못하는 형식입니다: {kind}")
    if "FINISHED" not in done:
        raise ValueError("Blender가 파일을 읽지 못했습니다")
    if kind in (".fbx", ".obj"):
        drop_outside(path.parent)
    return []


def drop_outside(folder):
    """모델과 함께 둔 그림만 남긴다. 만든 PC의 경로가 적혀 있으면 같은 자리에 있는 이 PC의 그림이 딸려 온다.

    뺀 그림 가운데 모델이 쓰던 것의 이름을 준다."""
    lost = []
    for image in list(bpy.data.images):
        if image.source in ("GENERATED", "VIEWER") or image.packed_files:
            continue
        # `resolve`는 다른 컴퓨터의 경로면 접속하므로 글자만 정리한다.
        file = Path(os.path.normpath(bpy.path.abspath(image.filepath)))
        if not (file.is_relative_to(folder) and file.exists()):
            if image.users:
                lost.append(re.split(r"[\\/]", image.filepath)[-1] or image.name)
            bpy.data.images.remove(image)
    return sorted(set(lost))


class Whole:
    """압축을 푸는 쪽은 1MB마다 끊어 주므로 달라는 만큼 모아 준다."""

    def __init__(self, raw):
        self.raw = raw

    def read(self, size):
        parts = []
        while size > 0 and (part := self.raw.read(size)):
            parts.append(part)
            size -= len(part)
        return b"".join(parts)


def check_blend(path):
    """열기만 해도 다른 파일을 읽는 BLEND를 막는다. 열기 전에 알아야 해서 내용을 직접 훑는다."""
    from _blendfile_header import BlendFileHeader, BlockHeader
    from blend_render_info import RawBlendFileReader

    with RawBlendFileReader(str(path)) as raw:
        file = Whole(raw)
        kind = BlendFileHeader(raw).create_block_header_struct()
        total, owner = 0, b""
        while True:
            block = BlockHeader(file, kind)
            code = block.code.rstrip(b"\0")
            if code == b"ENDB":
                return
            if code != b"DATA":
                owner = code
            total += block.size
            if block.size < 0 or total > MAX_BLEND:
                raise ValueError(f"풀면 {MAX_BLEND >> 30}GB가 넘는 BLEND는 열지 않습니다")
            data = file.read(block.size)
            if len(data) < block.size:
                raise ValueError("BLEND가 중간에 끊겼습니다")
            if code == b"LI":
                raise ValueError(
                    "다른 BLEND의 모델을 끌어 쓰는 파일입니다. "
                    "Blender에서 오브젝트 > 관계 > 로컬을 만들기(Make Local)로 이 파일에 옮겨 담아 저장한 뒤 다시 가져와 주세요"
                )
            # 담아 둔 그림은 압축된 숫자라 경로처럼 보이는 곳이 우연히 생긴다. 번호가 0이면 구조체가 아닌 덩어리다.
            if code == b"DATA" and block.sdna_index == 0 and data.startswith(PICTURE):
                continue
            # 장면 자체에는 그림을 저장할 곳만 적혀 있다.
            if owner not in NOT_CONTENT and code != b"SC" and NETWORK.search(data):
                raise ValueError("다른 컴퓨터의 파일을 가리켜 열지 않았습니다")


def open_blend(path):
    """BLEND에서 화면에 보이는 것만 남긴다. 적힌 스크립트는 실행하지 않는다."""
    check_blend(path)
    done = bpy.ops.wm.open_mainfile(filepath=str(path), load_ui=False, use_scripts=False)
    if "FINISHED" not in done:
        raise ValueError("Blender가 파일을 읽지 못했습니다")
    lost = drop_outside(path.parent)
    for cache in list(bpy.data.cache_files):
        bpy.data.cache_files.remove(cache)
    # 뼈대는 숨겨 두고 쓰는 일이 많다. 자식이 있는 것을 지우면 자식이 움직인다.
    hidden = [
        o
        for o in bpy.context.scene.objects
        if not (o.visible_get() or o.type == "ARMATURE" or o.children)
    ]
    shapes = [o for o in bpy.context.scene.objects if o.type == "MESH" and o not in hidden]
    if not shapes:
        raise ValueError("화면에 보이는 메시가 없습니다")
    # 뼈를 따라다니는 도우미가 있어 기본 자세에서 적용한다.
    rigs = [(rig, rig.pose_position) for rig in bpy.data.armatures]
    for rig, _ in rigs:
        rig.pose_position = "REST"
    for i, shape in enumerate(shapes):
        tell("모양을 정리하고 있습니다", i, len(shapes))
        bake_modifiers(shape)
    for rig, pose in rigs:
        rig.pose_position = pose
    # 숨긴 도우미가 모양을 다듬기도 하므로 다 적용한 뒤에 지운다.
    for shape in hidden:
        bpy.data.objects.remove(shape)
    return lost


def bake_modifiers(shape):
    """대칭처럼 모양을 만드는 모디파이어를 적용한다. 뼈의 움직임과 표정은 남긴다."""
    mine = [m for m in shape.modifiers if m.type != "ARMATURE"]
    if not any(m.show_viewport for m in mine):
        return
    bones = [(m, m.show_viewport) for m in shape.modifiers if m.type == "ARMATURE"]
    for m, _ in bones:
        m.show_viewport = False

    def bake():
        graph = bpy.context.evaluated_depsgraph_get()
        return bpy.data.meshes.new_from_object(
            shape.evaluated_get(graph), preserve_all_data_layers=True, depsgraph=graph
        )

    old = shape.data.shape_keys
    faces = []
    if old:
        # 표정을 하나씩만 켜고 모디파이어를 적용한 모양을 뜬다.
        shape.show_only_shape_key = True
        for i, key in enumerate(old.key_blocks):
            shape.active_shape_key_index = i
            mesh = bake()
            at = numpy.empty(len(mesh.vertices) * 3, numpy.float32)
            mesh.vertices.foreach_get("co", at)
            bpy.data.meshes.remove(mesh)
            if faces and len(faces[0]) != len(at):
                raise ValueError(
                    f"'{shape.name}'의 표정 '{key.name}'에 모디파이어를 적용하면 점의 수가 "
                    "달라져 옮길 수 없습니다. Blender에서 이 표정을 지운 뒤 다시 가져와 주세요"
                )
            faces.append(at)
        shape.active_shape_key_index = 0
    made = bake()
    leads = [m.target for m in mine if m.type == "SURFACE_DEFORM" and m.show_viewport and m.target]
    for m in mine:
        shape.modifiers.remove(m)
    made.name = shape.data.name
    shape.data = made
    if old:
        shape.show_only_shape_key = False
        for key, at in zip(old.key_blocks, faces):
            new = shape.shape_key_add(name=key.name, from_mix=False)
            new.data.foreach_set("co", at)
            new.slider_min, new.slider_max = key.slider_min, key.slider_max
            new.value, new.mute = key.value, key.mute
        for key in old.key_blocks:
            new = made.shape_keys.key_blocks
            new[key.name].relative_key = new[key.relative_key.name]
        if had := old.animation_data:
            now = made.shape_keys.animation_data_create()
            if had.action:
                now.action, now.action_slot = had.action, had.action_slot
            for driver in had.drivers:
                now.drivers.from_existing(src_driver=driver)
    for m, seen in bones:
        m.show_viewport = seen
    if leads and not bones:
        follow(shape, leads[0])


def follow(shape, lead):
    """뼈가 아니라 뼈로 움직이는 다른 메시를 따라가던 것에 가장 가까운 점의 뼈 가중치를 준다."""
    rig = next((m.object for m in lead.modifiers if m.type == "ARMATURE" and m.object), None)
    if not rig:
        return
    seen = lead.evaluated_get(bpy.context.evaluated_depsgraph_get())
    mesh = seen.to_mesh()
    near = KDTree(len(mesh.vertices))
    for v in mesh.vertices:
        near.insert(seen.matrix_world @ v.co, v.index)
    near.balance()
    names = [g.name for g in lead.vertex_groups]
    shape.vertex_groups.clear()
    for v in shape.data.vertices:
        _, at, _ = near.find(shape.matrix_world @ v.co)
        for g in mesh.vertices[at].groups if at is not None else ():
            name = names[g.group]
            if name in rig.data.bones:
                group = shape.vertex_groups.get(name) or shape.vertex_groups.new(name=name)
                group.add([v.index], g.weight, "REPLACE")
    seen.to_mesh_clear()
    shape.modifiers.new("Armature", "ARMATURE").object = rig


def curves():
    for action in bpy.data.actions:
        for layer in action.layers:
            for strip in layer.strips:
                for bag in strip.channelbags:
                    yield from bag.fcurves


def keys(curve, name):
    out = numpy.empty(len(curve.keyframe_points) * 2, numpy.float32)
    curve.keyframe_points.foreach_get(name, out)
    return out


def fit_frames():
    """모든 키가 프레임에 놓이는 가장 느린 빠르기로 맞춘다. 저장할 때 프레임 사이의 키는 잘린다."""
    render = bpy.context.scene.render
    now = render.fps / render.fps_base
    times = [keys(c, "co")[::2] / now for c in curves()]
    if not times:
        return
    times = numpy.unique(numpy.concatenate(times))

    def fits(fps):
        return numpy.abs(times * fps - numpy.round(times * fps)).max() < 0.01

    fps = next(filter(fits, FPS), FPS[-1])
    for curve in curves():
        for name in ("co", "handle_left", "handle_right"):
            moved = keys(curve, name)
            moved[::2] *= fps / now
            if name == "co":
                # 끝이 28.999가 되면 마지막 프레임이 빠진다.
                near = numpy.round(moved[::2])
                moved[::2] = numpy.where(abs(moved[::2] - near) < 0.01, near, moved[::2])
            curve.keyframe_points.foreach_set(name, moved)
        curve.update()
    render.fps, render.fps_base = fps, 1


def computed_color(material):
    """색을 그림이나 값 하나가 아니라 계산으로 내는 재질인지."""
    tree = material.node_tree
    ends = [n for n in tree.nodes if n.type == "OUTPUT_MATERIAL" and n.is_active_output] if tree else []
    links = ends[0].inputs["Surface"].links if ends else []
    if not links or links[0].from_node.type != "BSDF_PRINCIPLED":
        return bool(links) and links[0].from_node.type == "GROUP"
    color = links[0].from_node.inputs["Base Color"]
    plain = ("RGB", "REROUTE", "ATTRIBUTE", "VERTEX_COLOR")
    return color.is_linked and color.links[0].from_node.type not in plain


def is_normal_map(scene, body, texture):
    """표면 방향 그림은 파란빛이 뚜렷하다. Blender는 범프에 넣은 높이 그림도 표면 방향 그림이라고 내보낸다."""
    index = scene["textures"][texture["index"]].get("source")
    view = scene["images"][index].get("bufferView") if index is not None else None
    if view is None:
        return True
    view = scene["bufferViews"][view]
    data = body[view.get("byteOffset", 0) :][: view["byteLength"]]
    image = bpy.data.images.new("확인", 1, 1)
    image.pack(data=data, data_len=len(data))
    image.source = "FILE"
    pixels = numpy.empty(len(image.pixels), numpy.float32)
    image.pixels.foreach_get(pixels)
    bpy.data.images.remove(image)
    if not len(pixels):
        return True
    red, green, blue = pixels.reshape(-1, 4).mean(0)[:3]
    return blue > max(red, green) + 0.1


def fix_materials(path):
    """GLB는 계산을 담지 못해 엉뚱한 색이 나간다. 그림 없이 나간 것을 Blender 화면의 대표 색으로 바꾸고,
    표면 방향 그림이 아닌 것을 뗀다. 바꾼 재질의 수를 (색, 높이 그림)으로 돌려준다."""
    glb = path.read_bytes()
    end = 20 + int.from_bytes(glb[12:16], "little")
    scene, changed, bumps, known = json.loads(glb[20:end]), 0, 0, {}
    # 정점에 칠한 색은 재질의 색과 곱해진다.
    parts = [p for m in scene.get("meshes", []) for p in m["primitives"]]
    painted = {p.get("material") for p in parts if "COLOR_0" in p["attributes"]}
    for i, made in enumerate(scene.get("materials", [])):
        coat = made.get("extensions", {}).get("KHR_materials_clearcoat", {})
        wrong = 0
        for holder, key in ((made, "normalTexture"), (coat, "clearcoatNormalTexture")):
            if key not in holder:
                continue
            source = scene["textures"][holder[key]["index"]].get("source")
            if source not in known:
                known[source] = is_normal_map(scene, glb[end + 8 :], holder[key])
            if not known[source]:
                del holder[key]
                wrong = 1
        bumps += wrong
        material = bpy.data.materials.get(made.get("name", ""))
        look = made.get("pbrMetallicRoughness") or {"metallicFactor": 0}
        if not material or i in painted or "baseColorTexture" in look or not computed_color(material):
            continue
        changed += 1
        color = list(material.diffuse_color)[:3]
        # 정하지 않은 대표 색은 0.8이다.
        if any(abs(c - 0.8) > 0.001 for c in color):
            alpha = look.get("baseColorFactor", [1])[-1]
            made["pbrMetallicRoughness"] = {**look, "baseColorFactor": [*color, alpha]}
    text = json.dumps(scene, ensure_ascii=False, separators=(",", ":")).encode()
    text += b" " * (-len(text) % 4)
    size = 20 + len(text) + len(glb) - end
    head = glb[:8] + size.to_bytes(4, "little") + len(text).to_bytes(4, "little") + glb[16:20]
    path.write_bytes(head + text + glb[end:])
    return changed, bumps


def tell(step, done, total):
    """지금 하는 일을 앱에 알린다. 앱이 읽는 중이라 못 쓰면 다음 소식에서 알린다."""
    news = json.dumps({"step": step, "done": done, "total": total}, ensure_ascii=False)
    with contextlib.suppress(OSError):
        job_file.with_name("progress.json").write_text(news, encoding="utf-8")


def tell_motions():
    """GLB를 쓰는 동안 몇 번째 동작을 옮기는지 알린다. 내보내기는 동작을 하나씩 걸고 프레임을 넘긴다."""
    total, seen = len(bpy.data.actions), set()

    def look(scene, _):
        moving = [o.animation_data for o in scene.objects if o.animation_data]
        new = {m.action.name for m in moving if m.action} - seen
        if new:
            seen.update(new)
            tell("동작을 옮기고 있습니다", len(seen), total)

    tell("GLB로 옮기고 있습니다", 0, 1)
    bpy.app.handlers.frame_change_post.append(look)


def convert(folder, input, output):
    """모델을 GLB로 바꾸고, Blender가 읽은 것을 센다."""
    bpy.ops.wm.read_factory_settings(use_empty=True)
    lost = load(folder / input)
    fit_frames()
    meshes = {o.data for o in bpy.context.scene.objects if o.type == "MESH"}
    for mesh in meshes:
        mesh.calc_loop_triangles()
    seen = {
        "meshes": len(meshes),
        "vertices": sum(len(m.vertices) for m in meshes),
        "faces": sum(len(m.polygons) for m in meshes),
        "triangles": sum(len(m.loop_triangles) for m in meshes),
        "materials": sorted(m.name for m in bpy.data.materials),
        "bones": sum(len(a.bones) for a in bpy.data.armatures),
        "clips": sorted(a.name for a in bpy.data.actions),
        "lost": lost,
    }
    game_bones, skipped = False, []
    if input.endswith(".blend"):
        # 손으로 잡고 움직이는 조종용 뼈가 더 많으면 몸을 움직이는 뼈만 내보낸다. 뼈가 수천 개면 끝나지 않는다.
        moving = sum(b.use_deform for a in bpy.data.armatures for b in a.bones)
        game_bones = 0 < moving < seen["bones"] - moving
        if game_bones:
            skipped.append(f"조종용 뼈 {seen['bones'] - moving}개")
        # 한 프레임뿐인 것은 움직임이 아니라 모아 둔 포즈다.
        poses = [a for a in bpy.data.actions if a.frame_range[0] == a.frame_range[1]]
        if poses:
            skipped.append(f"한 프레임뿐인 포즈 {len(poses)}개")
        bpy.data.batch_remove(poses)
    tell_motions()
    bpy.ops.export_scene.gltf(
        filepath=str(folder / output),
        export_def_bones=game_bones,
        # 재질이 쓰지 않는 정점 색이 있으면 흰색을 하나 더 만들어 넣는다.
        export_all_vertex_colors=not input.endswith(".blend"),
        export_format="GLB",
        use_active_scene=True,
        export_animation_mode="ACTIONS",
        export_anim_slide_to_zero=True,
    )
    if input.endswith(".blend"):
        colors, bumps = fix_materials(folder / output)
        skipped += [f"계산으로 내는 색 {colors}개"] * bool(colors)
        skipped += [f"높이 그림 {bumps}개"] * bool(bumps)
    return {"seen": {**seen, "skipped": skipped}}


def open_mpfb():
    """몸을 만드는 애드온 MPFB를 이번 실행에서만 켜고, 모듈의 이름과 버전을 준다."""
    found = [m for m in addon_utils.modules(refresh=True) if m.__name__.split(".")[-1] == "mpfb"]
    if not found:
        raise ValueError("Blender에 MPFB가 없습니다. Get Extensions에서 설치해 주세요")
    name, version = found[0].__name__, tuple(found[0].bl_info["version"])
    said = ".".join(map(str, version))
    if version[:2] != MPFB[:2] or version < MPFB:
        tried = ".".join(map(str, MPFB))
        raise ValueError(f"MPFB {said}는 확인하지 않은 버전입니다. {tried}이 필요합니다")
    # 설정에 이름이 없으면 켜다가 멈춘다. 설정은 저장하지 않는다.
    if not addon_utils.enable(name, default_set=True):
        raise ValueError(f"MPFB {said}를 켜지 못했습니다")
    return name, said


def make_body(folder, output, gender, age, muscle, weight, height_m, rig):
    """체형 값으로 뼈대가 있는 몸을 만든다. 같은 값과 같은 버전이면 정점이 모두 같다."""
    bpy.ops.wm.read_factory_settings(use_empty=True)
    tell("몸 만드는 도구를 켜고 있습니다", 0, 3)
    mpfb, version = open_mpfb()
    services = f"{mpfb}.services."
    human = importlib.import_module(services + "humanservice").HumanService
    target = importlib.import_module(services + "targetservice").TargetService
    shape = target.get_default_macro_info_dict()
    shape.update(gender=gender, age=age, muscle=muscle, weight=weight)

    def build(height, scale):
        for old in list(bpy.data.objects):
            bpy.data.objects.remove(old)
        body = human.create_human(scale=scale, macro_detail_dict={**shape, "height": height})
        return body, float(numpy.ptp(points()[:, 2]))

    # 키를 정하는 값은 0~1이고 길이가 아니다. 클수록 크므로 반씩 좁혀 비슷한 값을 찾는다. 값이 이어지지 않는
    # 곳이 있어 남은 차이는 몸 전체의 크기로 맞춘다.
    tell("키를 맞추고 있습니다", 1, 3)
    low, high = 0.0, 1.0
    for _ in range(6):
        middle = (low + high) / 2
        _, made = build(middle, 0.1)
        low, high = (middle, high) if made < height_m else (low, middle)
    body, _ = build(middle, 0.1 * height_m / made)

    tell("GLB로 옮기고 있습니다", 2, 3)
    bones = human.add_builtin_rig(body, rig)
    # 뼈대를 붙일 때만 쓰는 보조 정점을 빼고 모양을 굳힌다. 뼈대는 빼 두었다가 다시 건다.
    for bend in [m for m in body.modifiers if m.type == "ARMATURE"]:
        body.modifiers.remove(bend)
    bpy.ops.object.select_all(action="DESELECT")
    bpy.context.view_layer.objects.active = body
    body.select_set(True)
    bpy.ops.object.convert(target="MESH")
    body.modifiers.new("bones", "ARMATURE").object = bones
    skin = bpy.data.materials.new("skin")
    skin.use_nodes = True
    look = skin.node_tree.nodes["Principled BSDF"].inputs
    look["Base Color"].default_value = (0.6, 0.42, 0.33, 1)
    look["Roughness"].default_value = 0.8
    body.data.materials.clear()
    body.data.materials.append(skin)
    body.name = body.data.name = "body"
    bpy.ops.export_scene.gltf(
        filepath=str(folder / output),
        export_format="GLB",
        use_active_scene=True,
        export_animations=False,
    )
    return {"mpfb": version}


def retopo(folder, input, output, goals):
    """메시마다 겉모양을 따라 고른 사각형으로 면을 새로 짠다.

    `input`과 `output`에는 메시마다 점(`번호.xyz`, 소수 셋)과 삼각형(`번호.tri`, 점의 번호 셋)이 있다. `goals`는
    메시마다 사각형의 수다. 짜지 못한 메시는 `output`에 없다.
    """
    (folder / output).mkdir(exist_ok=True)
    for i, goal in enumerate(goals):
        tell("면을 다시 짜고 있습니다", i, len(goals))
        points = numpy.fromfile(folder / input / f"{i}.xyz", "<f4").reshape(-1, 3)
        faces = numpy.fromfile(folder / input / f"{i}.tri", "<u4").reshape(-1, 3)
        made = weave(points, faces, goal)
        if made:
            for data, kind, name in zip(made, ("<f4", "<u4"), ("xyz", "tri"), strict=True):
                data.astype(kind).tofile(folder / output / f"{i}.{name}")
    return {}


def area(shape):
    return sum(p.area for p in shape.polygons)


def closed(shape):
    """구멍이 없는가. 홀로 떨어진 면은 빼고, 면 몇 개가 빠진 작은 구멍은 메운다."""
    mesh = bmesh.new()
    mesh.from_mesh(shape)
    alone = [f for f in mesh.faces if all(e.is_boundary for e in f.edges)]
    bmesh.ops.delete(mesh, geom=alone, context="FACES")
    bmesh.ops.holes_fill(mesh, edges=mesh.edges, sides=8)
    whole = not any(e.is_boundary for e in mesh.edges)
    if whole:
        mesh.to_mesh(shape)
    mesh.free()
    return whole


def weave(points, faces, goal):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    # QuadriFlow는 0.0001보다 짧은 모서리가 있으면 짜지 않으므로 크게 키워서 하고 되돌린다.
    low, high = points.min(0), points.max(0)
    grown = 1000 / max(float((high - low).max()), 1e-12)
    shape = bpy.data.meshes.new("before")
    shape.from_pydata((points - low) * grown, [], faces.tolist())
    before = bpy.data.objects.new("before", shape)
    # 촘촘한 곳과 성긴 곳이 섞여 있으면 성긴 곳이 찢어진다. 닫힌 모양이면 먼저 고르게 쪼갠다. 열린 천은 그러면
    # 두꺼워지므로 바로 짠다.
    side = math.sqrt(area(shape) / goal)
    for even in (True, False):
        after = add("after", shape.copy())
        bpy.context.view_layer.objects.active = after
        after.select_set(True)
        if even:
            if not closed(after.data):
                bpy.data.objects.remove(after)
                continue
            after.data.remesh_voxel_size = side * 0.4
            bpy.ops.object.voxel_remesh()
            # 겹쳐 있던 속이 많이 사라졌으면 처음 모양에서 바로 짠다.
            if not 0.75 < area(after.data) / area(shape) < 1.25:
                bpy.data.objects.remove(after)
                continue
        # 짜지 못하면 연산자가 오류를 낸다.
        with contextlib.suppress(RuntimeError):
            done = bpy.ops.object.quadriflow_remesh(
                mode="FACES",
                target_faces=goal,
                use_preserve_boundary=True,
                use_preserve_sharp=False,
                use_mesh_symmetry=False,
            )
            if "FINISHED" in done and len(after.data.polygons):
                break
        bpy.data.objects.remove(after)
    else:
        return None
    snap = after.modifiers.new("snap", "SHRINKWRAP")
    snap.target = before
    bpy.ops.object.modifier_apply(modifier="snap")
    after.data.calc_loop_triangles()
    made = numpy.empty(len(after.data.vertices) * 3, "f4")
    after.data.vertices.foreach_get("co", made)
    woven = numpy.empty(len(after.data.loop_triangles) * 3, "i4")
    after.data.loop_triangles.foreach_get("vertices", woven)
    return made.reshape(-1, 3) / grown + low, woven


def points():
    """보이는 자세 그대로의 모든 정점."""
    graph, found = bpy.context.evaluated_depsgraph_get(), []
    for shape in bpy.context.scene.objects:
        if shape.type != "MESH":
            continue
        shape = shape.evaluated_get(graph)
        mesh = shape.to_mesh()
        at = numpy.empty(len(mesh.vertices) * 3, numpy.float32)
        mesh.vertices.foreach_get("co", at)
        found.append(place(shape.matrix_world, at.reshape(-1, 3)))
        shape.to_mesh_clear()
    return numpy.concatenate(found) if found else numpy.empty((0, 3))


def pose(time):
    """`time`초일 때의 모든 정점."""
    scene = bpy.context.scene
    frame = time * scene.render.fps / scene.render.fps_base
    scene.frame_set(math.floor(frame), subframe=frame % 1)
    return points()


def place(matrix, at):
    return at @ numpy.array(matrix.to_3x3()).T + numpy.array(matrix.translation)


def add(name, data):
    new = bpy.data.objects.new(name, data)
    bpy.context.scene.collection.objects.link(new)
    return new


def top_left_soft(camera):
    """그림의 왼쪽 위 앞에서 비추는 해와, 어디에서나 같은 밝기. 가장 밝은 곳이 재질의 색이 된다."""
    sun = add("sun", bpy.data.lights.new("sun", "SUN"))
    sun.data.energy = math.pi / 2
    sun.data.angle = 0
    sun.parent = camera
    tilt = math.radians(-35)
    sun.matrix_local = Matrix.Rotation(tilt, 4, "Y") @ Matrix.Rotation(tilt, 4, "X")
    world = bpy.context.scene.world = bpy.data.worlds.new("world")
    world.use_nodes = True
    background = world.node_tree.nodes["Background"].inputs
    background["Color"].default_value = (1, 1, 1, 1)
    background["Strength"].default_value = 0.5


LIGHTS = {"top_left_soft": top_left_soft}
ENGINES = {"eevee": "BLENDER_EEVEE"}


def wire(look, away, near):
    """모든 모양에 씌울 재질. 깊이와 표면 방향은 빛과 상관없이 값을 그대로 색으로 낸다."""
    new = bpy.data.materials.new(look)
    new.use_nodes = True
    tree = new.node_tree
    tree.nodes.clear()

    def node(kind, *inputs, **settings):
        made = tree.nodes.new(f"ShaderNode{kind}")
        for name, value in settings.items():
            setattr(made, name, value)
        for i, value in enumerate(inputs):
            if isinstance(value, bpy.types.NodeSocket):
                tree.links.new(value, made.inputs[i])
            else:
                made.inputs[i].default_value = value
        return made

    if look == "clay":
        shade = node("BsdfDiffuse", (0.5, 0.5, 0.5, 1), 1)
    elif look == "depth":
        far = node("CameraData").outputs["View Z Depth"]
        shade = node("Emission", node("MapRange", far, away, near, 0, 1).outputs[0], 1)
    else:
        world = node("NewGeometry").outputs["Normal"]
        turn = node("VectorTransform", world, vector_type="NORMAL")
        turn.convert_from, turn.convert_to = "WORLD", "CAMERA"
        # 카메라의 앞이 +Z로 나오므로 뒤집어, 보는 사람을 향하는 면이 +Z가 되게 한다.
        half = node("VectorMath", turn.outputs[0], (0.5, 0.5, -0.5), (0.5, 0.5, 0.5))
        half.operation = "MULTIPLY_ADD"
        shade = node("Emission", half.outputs[0], 1)
    node("OutputMaterial", shade.outputs[0])
    return new


def render_views(
    folder,
    input,
    output,
    azimuths_deg,
    times_s,
    loop_s,
    elevation_deg,
    pixels_per_meter,
    width,
    height,
    anchor,
    supersample,
    light,
    engine,
    look,
):
    """원점이 언제나 `anchor`에 오게 하고, 카메라를 돌려 가며 `times_s`마다 그린다.

    `loop_s`초마다 되풀이하는 동작은 옮겨 가는 만큼 카메라가 따라간다. 방향마다 프레임 순서대로 번호를 붙이고,
    모양이 차지하는 자리와 옮겨 간 거리를 함께 알린다. `look`이 `color`가 아니면 재질 대신 점토, 깊이, 표면
    방향을 그린다. 깊이는 모든 방향에서 가장 먼 곳이 0, 가장 가까운 곳이 1이고, 그 두 곳이 원점보다 카메라에
    얼마나 가까운지(m)를 알린다.
    """
    bpy.ops.wm.read_factory_settings(use_empty=True)
    load(folder / input)
    for lamp in list(bpy.data.lights):
        bpy.data.lights.remove(lamp)
    if not len(pose(0)):
        raise ValueError("그릴 모양이 없습니다")
    # 처음과 끝의 자세가 같은 동작이면, 그 사이에 옮겨 간 만큼이 앞으로 나아간 거리다.
    moved = numpy.zeros(3)
    if loop_s:
        moved[:2] = (pose(loop_s).mean(0) - pose(0).mean(0))[:2]

    scene = bpy.context.scene
    camera = scene.camera = add("camera", bpy.data.cameras.new("camera"))
    camera.data.type = "ORTHO"
    camera.data.sensor_fit = "HORIZONTAL"
    camera.data.ortho_scale = width / pixels_per_meter
    LIGHTS[light](camera)

    render = scene.render
    render.engine = ENGINES[engine]
    render.resolution_x = width * supersample
    render.resolution_y = height * supersample
    render.resolution_percentage = 100
    render.film_transparent = True
    # 가장자리를 섞지 않는다. 섞는 일은 앱이 도트로 줄이면서 한다.
    render.filter_size = 0.01
    scene.eevee.taa_render_samples = 1
    render.dither_intensity = 0
    render.image_settings.file_format = "PNG"
    render.image_settings.color_mode = "RGBA"
    render.image_settings.color_depth = "8"
    scene.view_settings.view_transform = "Standard"
    if look == "clay":
        # 사람이 보고 따라 그릴 그림이라 가장자리를 부드럽게 한다.
        render.filter_size = 1.5
        scene.eevee.taa_render_samples = 16
    elif look != "color":
        scene.view_settings.view_transform = "Raw"
        render.image_settings.color_depth = "16"

    x, y = anchor
    bounds = [None] * (len(azimuths_deg) * len(times_s))
    depth = None
    for frame, time in enumerate(times_s):
        here = moved * (time / loop_s) if loop_s else moved
        at = pose(time) - here
        far = float(numpy.linalg.norm(at, axis=1).max()) + 1
        camera.data.clip_start = far / 1000
        camera.data.clip_end = far * 2
        aim = Matrix.Rotation(math.radians(90 - elevation_deg), 4, "X") @ Matrix.Translation(
            ((width / 2 - x) / pixels_per_meter, (y - height / 2) / pixels_per_meter, far)
        )
        if look != "color":
            turns = [Matrix.Rotation(math.radians(a), 4, "Z") @ aim for a in azimuths_deg]
            ahead = numpy.concatenate([place(t.inverted(), at)[:, 2] for t in turns]) + far
            depth = [float(ahead.min()), float(ahead.max())]
            scene.view_layers[0].material_override = wire(look, far - depth[0], far - depth[1])
        for row, azimuth in enumerate(azimuths_deg):
            i = row * len(times_s) + frame
            turn = Matrix.Rotation(math.radians(azimuth), 4, "Z") @ aim
            seen = place(turn.inverted(), at) * pixels_per_meter
            across, down = seen[:, 0] + width / 2, height / 2 - seen[:, 1]
            bounds[i] = [float(v) for v in (across.min(), down.min(), across.max(), down.max())]
            camera.matrix_world = Matrix.Translation(here) @ turn
            render.filepath = str(folder / output / f"{i:04}.png")
            bpy.ops.render.render(write_still=True)
    return {"bounds": bounds, "moved_m": [float(moved[0]), float(-moved[1])], "depth_m": depth}


# 할 수 있는 일과, 그 일이 받는 값.
KINDS = {
    "convert": (convert, {"input", "output"}),
    "make_body": (
        make_body,
        {"output", "gender", "age", "muscle", "weight", "height_m", "rig"},
    ),
    "retopo": (retopo, {"input", "output", "goals"}),
    "render_views": (
        render_views,
        {
            "input",
            "output",
            "azimuths_deg",
            "times_s",
            "loop_s",
            "elevation_deg",
            "pixels_per_meter",
            "width",
            "height",
            "anchor",
            "supersample",
            "light",
            "engine",
            "look",
        },
    ),
}


def main(path):
    job = json.loads(path.read_text(encoding="utf-8"))
    if job.pop("schema", None) != SCHEMA:
        raise ValueError("모르는 job.json입니다")
    kind = job.pop("kind", None)
    if kind not in KINDS:
        raise ValueError(f"모르는 일입니다: {kind}")
    work, names = KINDS[kind]
    if set(job) != names:
        raise ValueError(f"모르거나 빠진 값이 있습니다: {sorted(set(job) ^ names)}")
    for name in (job[key] for key in ("input", "output") if key in job):
        if not (path.parent / name).resolve().is_relative_to(path.parent):
            raise ValueError(f"작업 폴더 밖을 가리킵니다: {name}")
    return work(path.parent, **job)


job_file = Path(sys.argv[sys.argv.index("--") + 1]).resolve()
try:
    result = main(job_file)
except Exception as e:
    result = {"error": str(e).strip()}
text = json.dumps({"schema": SCHEMA, **result}, ensure_ascii=False)
job_file.with_name("result.json").write_text(text, encoding="utf-8")
sys.exit("error" in result)
