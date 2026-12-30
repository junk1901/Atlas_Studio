// 내보낸 파일을 Unity가 실제로 읽은 대로 적고 그린다. Rust 시험이 이 값과 그림을 견준다.
using System.IO;
using System.Linq;
using UnityEditor;
using UnityEditor.Animations;
using UnityEngine;

public static class Check
{
    public static void Run()
    {
        using var said = new StreamWriter("read.txt");
        foreach (var name in new[] { "걷기", "잘라 낸 걷기" })
        {
            var folder = $"Assets/character/{name}";
            var sprites = AssetDatabase.LoadAllAssetsAtPath(folder + ".png").OfType<Sprite>().ToArray();
            var picture = AssetDatabase.LoadAssetAtPath<Texture2D>(folder + ".png");
            said.WriteLine($"{name} sprites {sprites.Length} {picture.filterMode} {picture.format}");
            var prefab = AssetDatabase.LoadAssetAtPath<GameObject>(folder + ".prefab");
            var controller = (AnimatorController)prefab.GetComponent<Animator>().runtimeAnimatorController;
            said.WriteLine($"{name} first {controller.layers[0].stateMachine.defaultState.name} {prefab.GetComponent<SpriteRenderer>().sprite.name}");
            foreach (var clip in controller.animationClips)
                said.WriteLine($"{name} clip {clip.name} {clip.length:0.000} {clip.isLooping} {clip.frameRate:0.0}");
            Draw(name, prefab);
        }
    }

    // 두 방향의 프레임 네 장씩을 발 위치(64, 116)에 맞춰 그린다. 100점이 1이다.
    static void Draw(string name, GameObject prefab)
    {
        var target = new RenderTexture(512, 256, 0, RenderTextureFormat.ARGB32);
        var camera = new GameObject("camera").AddComponent<Camera>();
        camera.orthographic = true;
        camera.orthographicSize = 1.28f;
        camera.transform.position = new Vector3(0, 0, -10);
        camera.clearFlags = CameraClearFlags.SolidColor;
        camera.backgroundColor = Color.clear;
        camera.targetTexture = target;
        var all = Enumerable.Range(0, 8).Select(i =>
        {
            var at = new Vector3((i % 4 * 128 + 64 - 256) / 100f, (128 - (i / 4 * 128 + 116)) / 100f, 0);
            var one = Object.Instantiate(prefab, at, Quaternion.identity);
            var animator = one.GetComponent<Animator>();
            animator.Play(new[] { "walk_S", "walk_N" }[i / 4], 0, (i % 4 + 0.5f) / 4);
            animator.Update(0);
            return one;
        }).ToArray();
        camera.Render();
        RenderTexture.active = target;
        var drawn = new Texture2D(512, 256, TextureFormat.RGBA32, false);
        drawn.ReadPixels(new Rect(0, 0, 512, 256), 0, 0);
        File.WriteAllBytes($"{name}.png", drawn.EncodeToPNG());
        RenderTexture.active = null;
        foreach (var one in all) Object.DestroyImmediate(one);
        Object.DestroyImmediate(camera.gameObject);
    }
}
