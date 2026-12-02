// Small C ABI around citro2d; all game drawing semantics live in Rust.
#include <3ds.h>
#include <citro2d.h>
#include <stdlib.h>
#include <string.h>

typedef struct { C3D_Tex tex; } ZeldaTexture;
static C3D_RenderTarget *screen, *canvas;
static C3D_Tex canvas_texture;
static bool first_frame;

void zelda_gpu_exit(void) {
    C3D_FrameSync();
    if (canvas) C3D_RenderTargetDelete(canvas);
    if (screen) C3D_RenderTargetDelete(screen);
    canvas = screen = NULL;
    if (canvas_texture.data) C3D_TexDelete(&canvas_texture);
    memset(&canvas_texture, 0, sizeof(canvas_texture));
    C2D_Fini();
    C3D_Fini();
}

bool zelda_gpu_init(void) {
    if (!C3D_Init(C3D_DEFAULT_CMDBUF_SIZE * 2)) return false;
    if (!C2D_Init(8192)) { C3D_Fini(); return false; }
    C2D_Prepare();
    screen = C2D_CreateScreenTarget(GFX_TOP, GFX_LEFT);
    if (!screen || !C3D_TexInitVRAM(&canvas_texture, 256, 256, GPU_RGBA8)) {
        zelda_gpu_exit(); return false;
    }
    C3D_TexSetFilter(&canvas_texture, GPU_NEAREST, GPU_NEAREST);
    C3D_TexSetWrap(&canvas_texture, GPU_CLAMP_TO_EDGE, GPU_CLAMP_TO_EDGE);
    canvas = C3D_RenderTargetCreateFromTex(&canvas_texture, GPU_TEXFACE_2D, 0, -1);
    if (!canvas) { zelda_gpu_exit(); return false; }
    first_frame = true;
    return true;
}

bool zelda_gpu_begin(void) {
    // Wait before Rust evicts textures used by the previous command buffer.
    if (!C3D_FrameBegin(C3D_FRAME_SYNCDRAW)) return false;
    if (first_frame) {
        C2D_TargetClear(canvas, C2D_Color32(255, 255, 255, 255));
        first_frame = false;
    }
    C2D_SceneBegin(canvas);
    C2D_ViewReset();
    C3D_DepthTest(false, GPU_ALWAYS, GPU_WRITE_COLOR);
    // The software canvas is always opaque. Keep its alpha while blending RGB.
    C3D_AlphaBlend(GPU_BLEND_ADD, GPU_BLEND_ADD, GPU_SRC_ALPHA,
        GPU_ONE_MINUS_SRC_ALPHA, GPU_ZERO, GPU_ONE);
    return true;
}

void zelda_gpu_end(void) { C3D_FrameEnd(0); }

ZeldaTexture *zelda_gpu_texture(const u32 *rgba, int width, int height) {
    if (width < 1 || height < 1 || width > 1024 || height > 1024) return NULL;
    int tw = 8, th = 8;
    while (tw < width) tw *= 2;
    while (th < height) th *= 2;
    ZeldaTexture *texture = calloc(1, sizeof(*texture));
    if (!texture) return NULL;
    if (!C3D_TexInit(&texture->tex, tw, th, GPU_RGBA8)) { free(texture); return NULL; }
    memset(texture->tex.data, 0, texture->tex.size);
    u32 *dst = texture->tex.data;
    for (int y = 0; y < height; ++y) {
        // PICA textures use Morton tiles and ABGR byte order. With Citro2D's
        // top=1 convention, source row zero occupies the first tiled row.
        unsigned ty = y;
        for (int x = 0; x < width; ++x) {
            unsigned morton = (x & 1) | ((ty & 1) << 1) | ((x & 2) << 1)
                | ((ty & 2) << 2) | ((x & 4) << 2) | ((ty & 4) << 3);
            unsigned offset = (ty & ~7u) * tw + (x & ~7u) * 8 + morton;
            dst[offset] = __builtin_bswap32(rgba[y * width + x]);
        }
    }
    C3D_TexSetFilter(&texture->tex, GPU_NEAREST, GPU_NEAREST);
    C3D_TexSetWrap(&texture->tex, GPU_CLAMP_TO_EDGE, GPU_CLAMP_TO_EDGE);
    C3D_TexFlush(&texture->tex);
    return texture;
}

void zelda_gpu_texture_delete(ZeldaTexture *texture) {
    C3D_TexDelete(&texture->tex);
    free(texture);
}

bool zelda_gpu_fill(int x, int y, int w, int h, u32 color) {
    return C2D_DrawRectSolid(x, y, 0, w, h, color);
}

bool zelda_gpu_image(ZeldaTexture *texture, int sx, int sy, int w, int h,
                     int transform, int x, int y, bool tinted, u32 color) {
    Tex3DS_SubTexture sub = { w, h, (float)sx / texture->tex.width,
        1.0f - (float)sy / texture->tex.height,
        (float)(sx + w) / texture->tex.width,
        1.0f - (float)(sy + h) / texture->tex.height };
    C2D_Image image = { &texture->tex, &sub };
    C2D_DrawParams params = { .pos = { x, y, w, h } };
    // MIDP inverse pixel mappings are tested against the software renderer.
    if (transform < 4) {
        if (transform & 2) params.pos.w = -w;
        if (transform & 1) params.pos.h = -h;
    } else {
        params.pos.x += h;
        params.angle = C3D_AngleFromDegrees(90);
        if (transform == 6 || transform == 7) params.pos.w = -w;
        if (transform == 4 || transform == 6) params.pos.h = -h;
    }
    C2D_ImageTint tint;
    if (tinted) C2D_PlainImageTint(&tint, color | 0xff000000u, 1.0f);
    return C2D_DrawImage(image, &params, tinted ? &tint : NULL);
}

bool zelda_gpu_present(int display_width) {
    // Flush rendering into the retained texture before sampling it on screen.
    C2D_Flush();
    C3D_FrameSplit(0);
    C2D_TargetClear(screen, C2D_Color32(0, 0, 0, 255));
    C2D_SceneBegin(screen);
    C2D_ViewReset();
    C3D_DepthTest(false, GPU_ALWAYS, GPU_WRITE_COLOR);
    Tex3DS_SubTexture sub = { 240, 208, 0, 1, 240.0f / 256, 1 - 208.0f / 256 };
    C2D_Image image = { &canvas_texture, &sub };
    return C2D_DrawImageAt(image, (400 - display_width) / 2, 0, 0, NULL,
                         display_width / 240.0f, 240.0f / 208);
}

// Diagnostic-only caller: transfer the completed canvas back for comparison.
// The linker discards this function from the normal game executable.
bool zelda_gpu_readback(u32 *rgba) {
    u32 *linear = linearAlloc(256 * 256 * 4);
    if (!linear) return false;
    C3D_SyncDisplayTransfer(canvas_texture.data, GX_BUFFER_DIM(256, 256),
        linear, GX_BUFFER_DIM(256, 256), GX_TRANSFER_FLIP_VERT(0) |
        GX_TRANSFER_OUT_TILED(0) | GX_TRANSFER_RAW_COPY(0) |
        GX_TRANSFER_IN_FORMAT(GX_TRANSFER_FMT_RGBA8) |
        GX_TRANSFER_OUT_FORMAT(GX_TRANSFER_FMT_RGBA8) |
        GX_TRANSFER_SCALING(GX_TRANSFER_SCALE_NO));
    GSPGPU_InvalidateDataCache(linear, 256 * 256 * 4);
    for (int y = 0; y < 208; ++y)
        for (int x = 0; x < 240; ++x)
            rgba[y * 240 + x] = __builtin_bswap32(linear[y * 256 + x]);
    linearFree(linear);
    return true;
}
