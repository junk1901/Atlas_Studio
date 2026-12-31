// 내보낸 타일을 Unity의 타일맵에 원래 자리대로 칠해 그림으로 남긴다. Rust 시험이 원래 타일과 견준다.
using System.IO;
using System.Linq;
using UnityEditor;
using UnityEngine;
using UnityEngine.Tilemaps;

public static class Tiles
{
    public static void Run()
    {
        var sprites = AssetDatabase.LoadAllAssetsAtPath("Assets/tile/마을.png").OfType<Sprite>().ToArray();
        File.WriteAllText("read.txt", $"{sprites.Length} {sprites[0].texture.filterMode} {sprites[0].bounds.size}");
        var map = new GameObject("map", typeof(Tilemap), typeof(TilemapRenderer)).GetComponent<Tilemap>();
        new GameObject("grid", typeof(Grid));
        map.transform.SetParent(GameObject.Find("grid").transform);
        foreach (var sprite in sprites)
        {
            // 이름의 끝이 번호다. 왼쪽 위가 0번이고 한 줄에 4칸이다.
            var i = int.Parse(sprite.name.Split('_').Last());
            var tile = ScriptableObject.CreateInstance<Tile>();
            tile.sprite = sprite;
            map.SetTile(new Vector3Int(i % 4, 2 - i / 4, 0), tile);
        }
        var target = new RenderTexture(64, 48, 0, RenderTextureFormat.ARGB32);
        var camera = new GameObject("camera").AddComponent<Camera>();
        camera.orthographic = true;
        camera.orthographicSize = 1.5f;
        camera.transform.position = new Vector3(2, 1.5f, -10);
        camera.clearFlags = CameraClearFlags.SolidColor;
        camera.backgroundColor = Color.clear;
        camera.targetTexture = target;
        camera.Render();
        RenderTexture.active = target;
        var drawn = new Texture2D(64, 48, TextureFormat.RGBA32, false);
        drawn.ReadPixels(new Rect(0, 0, 64, 48), 0, 0);
        File.WriteAllBytes("drawn.png", drawn.EncodeToPNG());
    }
}
