// 푸른 바탕 위에 이펙트 둘의 첫 장을 나란히 그려 그림으로 남긴다. Rust 시험이 색을 견준다.
using System.IO;
using UnityEditor;
using UnityEngine;

public static class Effect
{
    public static void Run()
    {
        // 색을 더한 값이 도구마다 같도록 감마 색 공간에서 견준다.
        PlayerSettings.colorSpace = ColorSpace.Gamma;
        var target = new RenderTexture(32, 16, 0, RenderTextureFormat.ARGB32, RenderTextureReadWrite.Linear);
        var camera = new GameObject("camera").AddComponent<Camera>();
        camera.orthographic = true;
        camera.orthographicSize = 0.08f;
        camera.transform.position = new Vector3(0, 0, -10);
        camera.clearFlags = CameraClearFlags.SolidColor;
        camera.backgroundColor = new Color32(40, 60, 80, 255);
        camera.targetTexture = target;
        for (var i = 0; i < 2; i++)
        {
            var name = new[] { "타격", "횃불" }[i];
            var prefab = AssetDatabase.LoadAssetAtPath<GameObject>($"Assets/character/{name}.prefab");
            Object.Instantiate(prefab, new Vector3(i * 0.16f - 0.08f, 0, 0), Quaternion.identity);
        }
        camera.Render();
        RenderTexture.active = target;
        var drawn = new Texture2D(32, 16, TextureFormat.RGBA32, false);
        drawn.ReadPixels(new Rect(0, 0, 32, 16), 0, 0);
        File.WriteAllBytes("이펙트.png", drawn.EncodeToPNG());
    }
}
