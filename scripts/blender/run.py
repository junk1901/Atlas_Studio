# SPDX-License-Identifier: GPL-3.0-or-later
"""Asset Studio가 Blender 안에서 실행하는 스크립트. 앱과는 job.json과 result.json으로만 이야기한다.

blender -b --factory-startup --disable-autoexec --offline-mode --python-exit-code 1
        -P run.py -- job.json
"""

import json
import math
import os
import re
import sys
from pathlib import Path

import bpy
import numpy
from mathutils import Matrix

SCHEMA = "asset-studio/blender-job@1"
FPS = (24, 25, 30, 50, 60, 120)
MAX_BLEND = 2 << 30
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
    for shape in list(bpy.context.scene.objects):
        if not (shape.visible_get() or shape.type == "ARMATURE" or shape.children):
            bpy.data.objects.remove(shape)
    shapes = [o for o in bpy.context.scene.objects if o.type == "MESH"]
    if not shapes:
        raise ValueError("화면에 보이는 메시가 없습니다")
    for shape in shapes:
        bake_modifiers(shape)
    return lost


def bake_modifiers(shape):
    """대칭처럼 모양을 만드는 모디파이어를 적용한다. 뼈의 움직임은 남긴다."""
    if shape.data.shape_keys:
        # 부드럽게 보이게 할 뿐이라 빼도 모양과 표정이 남는다. MULTIRES는 조각한 모양이 있어 남긴다.
        for m in [m for m in shape.modifiers if m.type == "SUBSURF"]:
            shape.modifiers.remove(m)
    mine = [m for m in shape.modifiers if m.type != "ARMATURE"]
    if not any(m.show_viewport for m in mine):
        return
    if shape.data.shape_keys:
        raise ValueError(
            f"'{shape.name}'에 표정(셰이프 키)과 적용하지 않은 모디파이어가 함께 있습니다. "
            "Blender에서 모디파이어를 적용한 뒤 다시 가져와 주세요"
        )
    bones = [(m, m.show_viewport) for m in shape.modifiers if m.type == "ARMATURE"]
    for m, _ in bones:
        m.show_viewport = False
    graph = bpy.context.evaluated_depsgraph_get()
    made = bpy.data.meshes.new_from_object(
        shape.evaluated_get(graph), preserve_all_data_layers=True, depsgraph=graph
    )
    for m in mine:
        shape.modifiers.remove(m)
    made.name = shape.data.name
    shape.data = made
    for m, seen in bones:
        m.show_viewport = seen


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
    bpy.ops.export_scene.gltf(
        filepath=str(folder / output),
        export_format="GLB",
        use_active_scene=True,
        export_animation_mode="ACTIONS",
        export_anim_slide_to_zero=True,
    )
    return {"seen": seen}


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
    for name in (job["input"], job["output"]):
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
