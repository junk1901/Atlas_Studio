// 내보낸 단추를 원래보다 크게 늘려 그림으로 남기고, 읽은 대로 적는다. Rust 시험이 원래 단추와 견준다.
using System.IO;
using UnityEditor;
using UnityEngine;

public static class Ui
{
    public static void Run()
    {
        var one = AssetDatabase.LoadAssetAtPath<Sprite>("Assets/ui/단추.png");
        var three = AssetDatabase.LoadAssetAtPath<Sprite>("Assets/ui/단추@3x.png");
        var font = AssetDatabase.LoadAssetAtPath<Font>("Assets/font/글꼴.ttf");
        File.WriteAllText("read.txt", $"{one.border} {three.border} {one.bounds.size == three.bounds.size} {font.fontNames[0]} {font.HasCharacter('가')}");
        Draw(one, 1);
        Draw(three, 3);
    }

    // 100점이 1이다. 키운 그림은 그만큼 큰 그림에 그린다.
    static void Draw(Sprite sprite, int n)
    {
        var button = new GameObject("button").AddComponent<SpriteRenderer>();
        button.sprite = sprite;
        button.drawMode = SpriteDrawMode.Sliced;
        button.size = new Vector2(0.6f, 0.4f);
        var target = new RenderTexture(60 * n, 40 * n, 0, RenderTextureFormat.ARGB32);
        var camera = new GameObject("camera").AddComponent<Camera>();
        camera.orthographic = true;
        camera.orthographicSize = 0.2f;
        camera.transform.position = new Vector3(0, 0, -10);
        camera.clearFlags = CameraClearFlags.SolidColor;
        camera.backgroundColor = Color.clear;
        camera.targetTexture = target;
        camera.Render();
        RenderTexture.active = target;
        var drawn = new Texture2D(60 * n, 40 * n, TextureFormat.RGBA32, false);
        drawn.ReadPixels(new Rect(0, 0, 60 * n, 40 * n), 0, 0);
        File.WriteAllBytes($"drawn-{n}.png", drawn.EncodeToPNG());
        RenderTexture.active = null;
        Object.DestroyImmediate(button.gameObject);
        Object.DestroyImmediate(camera.gameObject);
    }
}
