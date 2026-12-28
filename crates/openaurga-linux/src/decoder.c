// A thin layer over FFmpeg, so that the Rust side doesn't depend on the layout of its structures.

#include <libavcodec/avcodec.h>
#include <libavutil/hwcontext.h>
#include <libavutil/imgutils.h>
#include <libavutil/opt.h>
#include <libavutil/pixdesc.h>
#include <stdlib.h>
#include <string.h>

struct decoder {
    AVCodecContext *context;
    AVPacket *packet;
    AVFrame *frame;
    AVBufferRef *device;
    enum AVPixelFormat on_card;
};

struct picture {
    AVFrame *frame;
    const uint8_t *planes[3];
    int strides[3];
    int width, height;
    int two_planes, bt601, full_range, on_gpu;
};

enum { PROCESSOR, VAAPI, NVDEC };

static enum AVPixelFormat choose(AVCodecContext *c, const enum AVPixelFormat *offered) {
    const struct decoder *d = c->opaque;
    for (const enum AVPixelFormat *f = offered; *f != AV_PIX_FMT_NONE; f++)
        if (*f == d->on_card)
            return *f;
    // The graphics card can't take this stream, so leave it to the processor.
    for (const enum AVPixelFormat *f = offered; *f != AV_PIX_FMT_NONE; f++)
        if (!(av_pix_fmt_desc_get(*f)->flags & AV_PIX_FMT_FLAG_HWACCEL))
            return *f;
    return AV_PIX_FMT_NONE;
}

void oa_decoder_close(struct decoder *d) {
    if (!d)
        return;
    avcodec_free_context(&d->context);
    av_packet_free(&d->packet);
    av_frame_free(&d->frame);
    av_buffer_unref(&d->device);
    free(d);
}

int oa_decoder_open(int hevc, int method, const char *device, int threads, struct decoder **out) {
    int error = AVERROR(ENOMEM);
    struct decoder *d = calloc(1, sizeof *d);
    if (!d)
        return error;
    d->on_card = AV_PIX_FMT_NONE;
    const AVCodec *codec = avcodec_find_decoder(hevc ? AV_CODEC_ID_HEVC : AV_CODEC_ID_H264);
    d->context = avcodec_alloc_context3(codec);
    d->packet = av_packet_alloc();
    d->frame = av_frame_alloc();
    if (!d->context || !d->packet || !d->frame)
        goto fail;
    if (method != PROCESSOR) {
        enum AVHWDeviceType type = method == VAAPI ? AV_HWDEVICE_TYPE_VAAPI : AV_HWDEVICE_TYPE_CUDA;
        if ((error = av_hwdevice_ctx_create(&d->device, type, device, NULL, 0)) < 0)
            goto fail;
        d->on_card = method == VAAPI ? AV_PIX_FMT_VAAPI : AV_PIX_FMT_CUDA;
        if (!(d->context->hw_device_ctx = av_buffer_ref(d->device)))
            goto fail;
    }
    AVCodecContext *c = d->context;
    c->opaque = d;
    c->get_format = choose;
    c->flags |= AV_CODEC_FLAG_LOW_DELAY;
    c->hwaccel_flags |= AV_HWACCEL_FLAG_ALLOW_PROFILE_MISMATCH;
    // Threads that each take a frame would hold frames back. Slices of one frame don't.
    c->thread_type = FF_THREAD_SLICE;
    c->thread_count = method == PROCESSOR ? threads : 1;
    if ((error = avcodec_open2(c, codec, NULL)) < 0)
        goto fail;
    *out = d;
    return 0;
fail:
    oa_decoder_close(d);
    return error;
}

int oa_decoder_send(struct decoder *d, const uint8_t *data, int size, int64_t time) {
    int error = av_new_packet(d->packet, size);
    if (error < 0)
        return error;
    memcpy(d->packet->data, data, size);
    d->packet->pts = time;
    error = avcodec_send_packet(d->context, d->packet);
    av_packet_unref(d->packet);
    return error;
}

// Returns 1 with a picture, 0 if there is none yet, or an error.
int oa_decoder_receive(struct decoder *d, struct picture *p) {
    int error = avcodec_receive_frame(d->context, d->frame);
    if (error == AVERROR(EAGAIN) || error == AVERROR_EOF)
        return 0;
    if (error < 0)
        return error;
    memset(p, 0, sizeof *p);
    AVFrame *f = av_frame_alloc();
    if (!f)
        return AVERROR(ENOMEM);
    p->on_gpu = d->frame->format == d->on_card;
    if (p->on_gpu) {
        if ((error = av_hwframe_transfer_data(f, d->frame, 0)) >= 0)
            error = av_frame_copy_props(f, d->frame);
        av_frame_unref(d->frame);
        if (error < 0) {
            av_frame_free(&f);
            return error;
        }
    } else {
        av_frame_move_ref(f, d->frame);
    }
    int three = f->format == AV_PIX_FMT_YUV420P || f->format == AV_PIX_FMT_YUVJ420P;
    if (!three && f->format != AV_PIX_FMT_NV12) {
        av_frame_free(&f);
        return AVERROR_PATCHWELCOME;
    }
    p->frame = f;
    p->width = f->width;
    p->height = f->height;
    p->two_planes = !three;
    for (int i = 0; i < (three ? 3 : 2); i++) {
        p->planes[i] = f->data[i];
        p->strides[i] = f->linesize[i];
    }
    // Streams that don't say follow the usual rule: BT.601 for SD and BT.709 for HD.
    p->bt601 = f->colorspace == AVCOL_SPC_BT470BG || f->colorspace == AVCOL_SPC_SMPTE170M ||
               (f->colorspace == AVCOL_SPC_UNSPECIFIED && f->height < 720);
    p->full_range = f->color_range == AVCOL_RANGE_JPEG || f->format == AV_PIX_FMT_YUVJ420P;
    return 1;
}

void oa_picture_free(AVFrame *f) {
    av_frame_free(&f);
}

void oa_error(int error, char *text, int size) {
    av_strerror(error, text, size);
}

static void (*log_line)(const char *);

static void log_message(void *from, int level, const char *format, va_list rest) {
    if (level > AV_LOG_ERROR)
        return;
    char text[512];
    static __thread int prefix = 1;
    av_log_format_line(from, level, format, rest, text, sizeof text, &prefix);
    text[strcspn(text, "\n")] = 0;
    log_line(text);
}

void oa_log_to(void (*line)(const char *)) {
    log_line = line;
    av_log_set_callback(log_message);
}
