// Rust에서 xatlas를 부르는 다리. xatlas의 구조체를 넘기지 않고 값만 옮긴다.
#include "xatlas.h"

using namespace xatlas;

typedef bool (*Going)(void *user, int step, int percent);

struct Bridge {
	Atlas *atlas;
	Going going;
	void *user;
};

static bool tell(ProgressCategory step, int percent, void *user)
{
	Bridge *b = (Bridge *)user;
	return b->going(b->user, (int)step, percent);
}

extern "C" {

Bridge *studio_uv_new(Going going, void *user)
{
	Bridge *b = new Bridge{ Create(), going, user };
	SetProgressCallback(b->atlas, tell, b);
	return b;
}

void studio_uv_free(Bridge *b)
{
	Destroy(b->atlas);
	delete b;
}

bool studio_uv_add(Bridge *b, const float *points, uint32_t count, const uint32_t *ids, uint32_t id_count)
{
	MeshDecl mesh;
	mesh.vertexPositionData = points;
	mesh.vertexPositionStride = sizeof(float) * 3;
	mesh.vertexCount = count;
	mesh.indexData = ids;
	mesh.indexCount = id_count;
	mesh.indexFormat = IndexFormat::UInt32;
	return AddMesh(b->atlas, mesh) == AddMeshError::Success;
}

void studio_uv_charts(Bridge *b)
{
	ComputeCharts(b->atlas);
}

// 한 장에 놓고 긴 변의 길이를 돌려준다. `texels`가 0이면 `side`쯤에 들어갈 크기를 어림해 적고, 아니면 그 크기로 놓는다.
uint32_t studio_uv_pack(Bridge *b, uint32_t side, uint32_t gap, float *texels)
{
	PackOptions options;
	options.resolution = *texels > 0 ? 0 : side; // 0이면 필요한 만큼 넓어진다
	options.padding = gap;
	options.texelsPerUnit = *texels;
	PackCharts(b->atlas, options);
	*texels = b->atlas->texelsPerUnit;
	return b->atlas->width > b->atlas->height ? b->atlas->width : b->atlas->height;
}

uint32_t studio_uv_pieces(const Bridge *b)
{
	return b->atlas->chartCount;
}

void studio_uv_size(const Bridge *b, uint32_t mesh, uint32_t *vertices, uint32_t *ids)
{
	*vertices = b->atlas->meshes[mesh].vertexCount;
	*ids = b->atlas->meshes[mesh].indexCount;
}

// 새 정점마다 자리(텍셀)와, 처음의 어느 정점이었는지.
void studio_uv_read(const Bridge *b, uint32_t mesh, float *uv, uint32_t *from, uint32_t *ids)
{
	const Mesh &m = b->atlas->meshes[mesh];
	for (uint32_t i = 0; i < m.vertexCount; i++) {
		uv[i * 2] = m.vertexArray[i].uv[0];
		uv[i * 2 + 1] = m.vertexArray[i].uv[1];
		from[i] = m.vertexArray[i].xref;
	}
	for (uint32_t i = 0; i < m.indexCount; i++)
		ids[i] = m.indexArray[i];
}

}
