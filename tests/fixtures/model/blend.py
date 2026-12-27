"""BLEND 시험 파일을 만든다. blender -b --factory-startup -P blend.py -- 폴더

실제 Blender가 있는 PC에서만 하는 시험이 그때그때 만들어 쓴다.
"""
import random
import sys
from pathlib import Path

import bpy

out = Path(sys.argv[sys.argv.index("--") + 1]).resolve()


def save(name, **more):
    bpy.ops.wm.save_as_mainfile(filepath=str(out / name), copy=True, **more)


def new(name, data, where=None):
    made = bpy.data.objects.new(name, data)
    (where or bpy.context.scene.collection).objects.link(made)
    return made


def picture(name, file=None):
    """그림 하나와 그것을 입힌 재질. `file`이 없으면 BLEND 안에 담는다."""
    image = bpy.data.images.new(name, 4, 4)
    if file is None:
        # 담은 그림 안에 우연히 경로처럼 보이는 바이트가 있어도 막으면 안 된다.
        kept = out / f"{name}.png"
        image.filepath_raw, image.file_format = str(kept), "PNG"
        image.save()
        data = kept.read_bytes() + b"\\\\server.example\\share\\a.png\0"
        # 1MB가 넘는 덩어리는 압축을 풀 때 나뉘어 나온다.
        data += random.Random(0).randbytes(3 << 20)
        image.pack(data=data, data_len=len(data))
        kept.unlink()
    else:
        image.source, image.filepath = "FILE", file
    made = bpy.data.materials.new(name)
    made.use_nodes = True
    tree = made.node_tree
    node = tree.nodes.new("ShaderNodeTexImage")
    node.image = image
    tree.links.new(node.outputs["Color"], tree.nodes["Principled BSDF"].inputs["Base Color"])
    return made


bpy.ops.wm.read_factory_settings(use_empty=True)
rig = bpy.data.armatures.new("뼈대")
bones = new("뼈대", rig)
bpy.context.view_layer.objects.active = bones
bpy.ops.object.mode_set(mode="EDIT")
for name, low, high in (("mixamorig:Hips", 0.1, 0.9), ("mixamorig:Spine", 0.9, 1.7)):
    bone = rig.edit_bones.new(name)
    bone.head, bone.tail = (0, 0, low), (0, 0, high)
rig.edit_bones[1].parent = rig.edit_bones[0]
bpy.ops.object.mode_set(mode="OBJECT")
bones.pose.bones[1].rotation_mode = "XYZ"
for frame, turn in ((1, 0), (25, 1), (49, 0)):
    bones.pose.bones[1].rotation_euler.x = turn
    bones.pose.bones[1].keyframe_insert("rotation_euler", frame=frame)
bones.animation_data.action.name = "숙이기"
bones.pose.bones[1].rotation_euler.x = 0

# 왼쪽 절반만 만들고 오른쪽은 대칭으로 만든 몸. 대칭을 적용하지 않으면 폭이 절반이다.
half = bpy.data.meshes.new("몸")
at = [(x, y, z) for z in (0, 1.7) for y in (-0.2, 0.2) for x in (0, 0.5)]
half.from_pydata(at, [], [(0, 2, 3, 1), (4, 5, 7, 6), (0, 1, 5, 4), (2, 6, 7, 3), (1, 3, 7, 5)])
half.uv_layers.new()
body = new("몸", half)
for name, points in (("mixamorig:Hips", range(4)), ("mixamorig:Spine", range(4, 8))):
    body.vertex_groups.new(name=name).add(list(points), 1, "REPLACE")
body.modifiers.new("대칭", "MIRROR")
body.modifiers.new("뼈대", "ARMATURE").object = bones
half.materials.append(picture("살"))
bones.hide_set(True)

# 화면에서 숨긴 도우미 모양. 몸보다 훨씬 크다.
helper = new("도우미", bpy.data.meshes.new("도우미"))
helper.data.from_pydata([(0, 0, 0), (9, 0, 0), (0, 0, 9)], [], [(0, 1, 2)])
helper.hide_set(True)
apart = bpy.data.collections.new("따로")
bpy.context.scene.collection.children.link(apart)
other = new("다른 도우미", helper.data, apart)
bpy.context.view_layer.layer_collection.children["따로"].exclude = True

# 열 때 저절로 돌게 해 둔 스크립트.
text = bpy.data.texts.new("run.py")
text.write(f"import pathlib; pathlib.Path({str(out / 'ran.txt')!r}).write_text('x')")
text.use_module = True

save("body.blend", compress=True)
save("plain.blend", compress=False)

# 그림이 파일 밖에 있다. 하나는 이 PC에 정말 있고 하나는 없다.
real = bpy.data.images.new("비밀", 4, 4)
real.filepath_raw, real.file_format = str(out / "비밀.png"), "PNG"
real.save()
bpy.data.images.remove(real)
half.materials.append(picture("밖", str(out / "비밀.png")))
half.materials.append(picture("옆", "//textures/옷.png"))
save("outside.blend")

picture("먼 곳", "\\\\server.example\\share\\a.png").use_fake_user = True
save("network.blend")

bpy.ops.wm.read_factory_settings(use_empty=True)
with bpy.data.libraries.load(str(out / "plain.blend"), link=True) as (had, want):
    want.objects = ["몸"]
bpy.context.scene.collection.objects.link(want.objects[0])
save("linked.blend")

bpy.ops.wm.open_mainfile(filepath=str(out / "plain.blend"))
body = bpy.data.objects["몸"]
body.shape_key_add(name="기본")
body.shape_key_add(name="웃음")
save("face.blend")

# 표정이 있는 모델은 흔히 부드럽게 보이는 모디파이어를 걸어 둔다.
body.modifiers.remove(body.modifiers["대칭"])
body.modifiers.new("부드럽게", "SUBSURF")
save("smooth.blend")
