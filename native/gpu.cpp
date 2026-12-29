// The only C++ in Mynah. TensorRT's API is C++ only, so this wraps the few calls the engine needs in plain C
// functions. Everything is loaded at run time: a PC without an NVIDIA driver gets an error message, not a crash.
#include <windows.h>
#include <cuda.h>
#include <NvInfer.h>
#include <NvOnnxParser.h>
#include <cstdio>
#include <fstream>
#include <memory>
#include <mutex>
#include <string>
#include <vector>

using namespace nvinfer1;

namespace {
std::mutex g_log_lock;
std::string g_log;             // newest TensorRT errors
thread_local std::string g_err;

struct Log : ILogger {
    void log(Severity s, char const* msg) noexcept override {
        if (s > Severity::kERROR) return;
        std::lock_guard<std::mutex> l(g_log_lock);
        if (g_log.size() < 4000) { g_log += msg; g_log += '\n'; }
    }
} g_logger;

using MakeFn = void* (*)(void*, int32_t);
using MakeRefitFn = void* (*)(void*, void*, int32_t);
using MakeParserFn = void* (*)(void*, void*, int);
MakeFn make_builder, make_runtime;
MakeRefitFn make_refitter;
MakeParserFn make_parser, make_parser_refitter;
std::wstring g_dir;
CUcontext g_ctx;
CUdevice g_dev;
IRuntime* g_runtime;
std::mutex g_runtime_lock;

int fail(std::string what) {
    std::lock_guard<std::mutex> l(g_log_lock);
    g_err = std::move(what);
    if (!g_log.empty()) { g_err += ": " + g_log; g_log.clear(); }
    return 1;
}
int cu(CUresult r, char const* what) {
    if (r == CUDA_SUCCESS) return 0;
    char const* name = nullptr;
    cuGetErrorName(r, &name);
    return fail(std::string(what) + " failed (" + (name ? name : "unknown") + ")");
}
std::wstring wide(char const* s) {
    int n = MultiByteToWideChar(CP_UTF8, 0, s, -1, nullptr, 0);
    std::wstring w(n, 0);
    MultiByteToWideChar(CP_UTF8, 0, s, -1, w.data(), n);
    w.resize(n - 1);
    return w;
}
bool read_all(char const* path, std::vector<char>& out) {
    std::ifstream f(wide(path).c_str(), std::ios::binary | std::ios::ate);
    if (!f) return false;
    out.resize(size_t(f.tellg()));
    f.seekg(0);
    return bool(f.read(out.data(), out.size()));
}
HMODULE load(wchar_t const* name) {
    return LoadLibraryExW((g_dir + L"\\" + name).c_str(), nullptr, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS);
}
template <class T> struct Drop { void operator()(T* p) const { delete p; } };
template <class T> using Own = std::unique_ptr<T, Drop<T>>;

struct Engine {
    ICudaEngine* engine = nullptr;
    IExecutionContext* ctx = nullptr;
    CUdeviceptr scratch = 0;
    size_t scratch_size = 0;
    ~Engine() { delete ctx; delete engine; if (scratch) cuMemFree(scratch); }
};
} // namespace

extern "C" {

char const* mg_error() { return g_err.c_str(); }

// Opens the graphics card. Needs only the driver. 0 ok, 1 error, 2 no usable NVIDIA GPU
int mg_open() {
    if (g_ctx) return cu(cuCtxSetCurrent(g_ctx), "Selecting the GPU");
    HMODULE drv = LoadLibraryW(L"nvcuda.dll");
    if (!drv) { fail("Mynah needs an NVIDIA graphics card, and no NVIDIA driver was found on this PC"); return 2; }
    int n = 0;
    if (cuInit(0) != CUDA_SUCCESS || cuDeviceGetCount(&n) != CUDA_SUCCESS || n == 0) { fail("Mynah needs an NVIDIA graphics card, and none was found"); return 2; }
    cuDeviceGet(&g_dev, 0);
    cuDevicePrimaryCtxSetFlags(g_dev, CU_CTX_SCHED_SPIN); // waiting for a block must not go through the scheduler
    CUcontext c;
    if (cu(cuDevicePrimaryCtxRetain(&c, g_dev), "Opening the GPU")) return 1;
    if (cu(cuCtxSetCurrent(c), "Selecting the GPU")) return 1;
    g_ctx = c;
    return 0;
}

int mg_init(char const* dll_dir) {
    if (int r = mg_open()) return r;
    if (g_runtime) return 0;
    g_dir = wide(dll_dir);
    HMODULE core = load(L"nvinfer_11.dll"), parser = load(L"nvonnxparser_11.dll");
    if (!core || !parser) return fail("The TensorRT files are missing from the runtime folder");
    make_builder = MakeFn(GetProcAddress(core, "createInferBuilder_INTERNAL"));
    make_runtime = MakeFn(GetProcAddress(core, "createInferRuntime_INTERNAL"));
    make_refitter = MakeRefitFn(GetProcAddress(core, "createInferRefitter_INTERNAL"));
    make_parser = MakeParserFn(GetProcAddress(parser, "createNvOnnxParser_INTERNAL"));
    make_parser_refitter = MakeParserFn(GetProcAddress(parser, "createNvOnnxParserRefitter_INTERNAL"));
    if (!make_builder || !make_runtime || !make_refitter || !make_parser || !make_parser_refitter) return fail("The TensorRT files do not match this version of Mynah");
    g_runtime = static_cast<IRuntime*>(make_runtime(&g_logger, NV_TENSORRT_VERSION));
    if (!g_runtime) return fail("TensorRT did not start");
    return 0;
}

// Which generation the card is (120 for the RTX 50 series) and the newest CUDA its driver knows (12090 for 12.9).
int mg_card(int* kind, int* driver) {
    int major = 0, minor = 0;
    cuDeviceGetAttribute(&major, CU_DEVICE_ATTRIBUTE_COMPUTE_CAPABILITY_MAJOR, g_dev);
    cuDeviceGetAttribute(&minor, CU_DEVICE_ATTRIBUTE_COMPUTE_CAPABILITY_MINOR, g_dev);
    *kind = major * 10 + minor;
    return cu(cuDriverGetVersion(driver), "Asking for the driver version");
}

// Name, compute capability and driver version. Engines are only valid for one combination of these.
int mg_device(char* out, int len) {
    char name[128] = {};
    int major = 0, minor = 0, drv = 0;
    cuDeviceGetName(name, sizeof name, g_dev);
    cuDeviceGetAttribute(&major, CU_DEVICE_ATTRIBUTE_COMPUTE_CAPABILITY_MAJOR, g_dev);
    cuDeviceGetAttribute(&minor, CU_DEVICE_ATTRIBUTE_COMPUTE_CAPABILITY_MINOR, g_dev);
    cuDriverGetVersion(&drv);
    snprintf(out, len, "%s|%d.%d|%d|%d", name, major, minor, drv, NV_TENSORRT_VERSION);
    return 0;
}

// Compile an ONNX file for this GPU. `ranges` is "input:axis:min:opt:max;..." for sizes that can change.
int mg_build(char const* onnx, char const* out, int level, int refit, char const* ranges) {
    if (cu(cuCtxSetCurrent(g_ctx), "Selecting the GPU")) return 1;
    // The compiler looks its own data file up by name only, which works once the file is already loaded.
    int major = 0, minor = 0;
    cuDeviceGetAttribute(&major, CU_DEVICE_ATTRIBUTE_COMPUTE_CAPABILITY_MAJOR, g_dev);
    cuDeviceGetAttribute(&minor, CU_DEVICE_ATTRIBUTE_COMPUTE_CAPABILITY_MINOR, g_dev);
    if (!load((L"nvinfer_builder_resource_sm" + std::to_wstring(major * 10 + minor) + L"_11.dll").c_str())) return fail("The runtime folder has no compiler data for this graphics card");
    Own<IBuilder> b(static_cast<IBuilder*>(make_builder(&g_logger, NV_TENSORRT_VERSION)));
    if (!b) return fail("TensorRT could not start its compiler");
    Own<INetworkDefinition> net(b->createNetworkV2(0));
    Own<nvonnxparser::IParser> p(static_cast<nvonnxparser::IParser*>(make_parser(net.get(), &g_logger, NV_ONNX_PARSER_VERSION)));
    if (!p || !p->parseFromFile(onnx, int(ILogger::Severity::kERROR))) return fail("A network file could not be read");
    Own<IBuilderConfig> c(b->createBuilderConfig());
    c->setBuilderOptimizationLevel(level);
    if (refit) c->setFlag(BuilderFlag::kREFIT);
    if (ranges && *ranges) {
        IOptimizationProfile* prof = b->createOptimizationProfile();
        for (int i = 0; i < net->getNbInputs(); i++) {
            ITensor* t = net->getInput(i);
            Dims d[3] = {t->getDimensions(), t->getDimensions(), t->getDimensions()};
            bool dynamic = false;
            std::string all = ranges;
            for (size_t at = 0; at < all.size();) {
                size_t end = all.find(';', at);
                if (end == std::string::npos) end = all.size();
                char name[64]; int axis; long long v[3];
                if (sscanf_s(all.substr(at, end - at).c_str(), "%63[^:]:%d:%lld:%lld:%lld", name, 64, &axis, &v[0], &v[1], &v[2]) == 5 && !strcmp(name, t->getName())) {
                    for (int k = 0; k < 3; k++) d[k].d[axis] = v[k];
                    dynamic = true;
                }
                at = end + 1;
            }
            if (!dynamic) continue;
            prof->setDimensions(t->getName(), OptProfileSelector::kMIN, d[0]);
            prof->setDimensions(t->getName(), OptProfileSelector::kOPT, d[1]);
            prof->setDimensions(t->getName(), OptProfileSelector::kMAX, d[2]);
        }
        c->addOptimizationProfile(prof);
    }
    Own<IHostMemory> plan(b->buildSerializedNetwork(*net, *c));
    if (!plan) return fail("TensorRT could not compile a network");
    // Write next to the target and rename, so an interrupted build never leaves half a file behind.
    std::wstring dst = wide(out), tmp = dst + L".part";
    { std::ofstream f(tmp.c_str(), std::ios::binary); if (!f.write(static_cast<char const*>(plan->data()), plan->size())) return fail("Could not save a compiled network"); }
    if (!MoveFileExW(tmp.c_str(), dst.c_str(), MOVEFILE_REPLACE_EXISTING)) return fail("Could not save a compiled network");
    std::lock_guard<std::mutex> l(g_log_lock);
    g_log.clear();
    return 0;
}

// `onnx` may be null. When set, the engine takes its weights from that file.
Engine* mg_load(char const* path, char const* onnx) {
    if (cu(cuCtxSetCurrent(g_ctx), "Selecting the GPU")) return nullptr;
    std::vector<char> blob;
    if (!read_all(path, blob)) { fail("A compiled network is missing"); return nullptr; }
    auto e = std::make_unique<Engine>();
    { std::lock_guard<std::mutex> l(g_runtime_lock); e->engine = g_runtime->deserializeCudaEngine(blob.data(), blob.size()); }
    if (!e->engine) { fail("A compiled network does not fit this GPU"); return nullptr; }
    if (onnx) {
        Own<IRefitter> r(static_cast<IRefitter*>(make_refitter(e->engine, &g_logger, NV_TENSORRT_VERSION)));
        Own<nvonnxparser::IParserRefitter> p(r ? static_cast<nvonnxparser::IParserRefitter*>(make_parser_refitter(r.get(), &g_logger, NV_ONNX_PARSER_VERSION)) : nullptr);
        if (!p || !p->refitFromFile(onnx) || !r->refitCudaEngine()) { fail("The voice's weights could not be loaded"); return nullptr; }
    }
    e->ctx = e->engine->createExecutionContext(ExecutionContextAllocationStrategy::kUSER_MANAGED);
    if (!e->ctx) { fail("Not enough GPU memory"); return nullptr; }
    return e.release();
}
void mg_unload(Engine* e) { cuCtxSetCurrent(g_ctx); delete e; }

int mg_bind(Engine* e, char const* name, void* addr, int64_t const* dims, int nd) {
    Dims d{};
    d.nbDims = nd;
    for (int i = 0; i < nd; i++) d.d[i] = dims[i];
    if (nd && !e->ctx->setInputShape(name, d)) return fail(std::string("Wrong size for ") + name);
    if (!e->ctx->setTensorAddress(name, addr)) return fail(std::string("Could not connect ") + name);
    return 0;
}
// Call after binding, before running: gives the engine working memory for exactly these sizes.
int mg_ready(Engine* e) {
    size_t need = e->ctx->updateDeviceMemorySizeForShapes();
    if (need > e->scratch_size) {
        if (e->scratch) cuMemFree(e->scratch);
        e->scratch = 0;
        if (cu(cuMemAlloc(&e->scratch, need), "Reserving GPU memory")) return 1;
        e->scratch_size = need;
    }
    e->ctx->setDeviceMemoryV2(reinterpret_cast<void*>(e->scratch), int64_t(e->scratch_size));
    return 0;
}
int mg_run(Engine* e, CUstream s) { return e->ctx->enqueueV3(cudaStream_t(s)) ? 0 : fail("A network failed to run"); }

void* mg_alloc(size_t bytes) {
    CUdeviceptr p = 0;
    if (cu(cuMemAlloc(&p, bytes), "Reserving GPU memory")) return nullptr;
    cuMemsetD8(p, 0, bytes);
    return reinterpret_cast<void*>(p);
}
void mg_free(void* p) { cuMemFree(CUdeviceptr(p)); }
void* mg_alloc_host(size_t bytes) {
    void* p = nullptr;
    if (cu(cuMemHostAlloc(&p, bytes, 0), "Reserving memory")) return nullptr;
    memset(p, 0, bytes);
    return p;
}
void mg_free_host(void* p) { cuMemFreeHost(p); }
int mg_upload(void* dst, void const* src, size_t n, CUstream s) { return cu(cuMemcpyHtoDAsync(CUdeviceptr(dst), src, n, s), "Sending to the GPU"); }
int mg_download(void* dst, void const* src, size_t n, CUstream s) { return cu(cuMemcpyDtoHAsync(dst, CUdeviceptr(src), n, s), "Reading from the GPU"); }
int mg_upload_now(void* dst, void const* src, size_t n) { return cu(cuMemcpyHtoD(CUdeviceptr(dst), src, n), "Sending to the GPU"); }

CUstream mg_stream() {
    CUstream s = nullptr;
    int lo = 0, hi = 0;
    cuCtxGetStreamPriorityRange(&lo, &hi);
    if (cu(cuStreamCreateWithPriority(&s, CU_STREAM_NON_BLOCKING, hi), "Opening a GPU stream")) return nullptr;
    return s;
}
void mg_stream_free(CUstream s) { cuStreamDestroy(s); }
int mg_wait(CUstream s) { return cu(cuStreamSynchronize(s), "Waiting for the GPU"); }
// Make `later` wait for everything already queued on `earlier`.
int mg_after(CUstream later, CUstream earlier) {
    CUevent ev;
    if (cu(cuEventCreate(&ev, CU_EVENT_DISABLE_TIMING), "Linking GPU streams")) return 1;
    int r = cu(cuEventRecord(ev, earlier), "Linking GPU streams") || cu(cuStreamWaitEvent(later, ev, 0), "Linking GPU streams");
    cuEventDestroy(ev);
    return r;
}
int mg_capture(CUstream s) { return cu(cuStreamBeginCapture(s, CU_STREAM_CAPTURE_MODE_THREAD_LOCAL), "Recording GPU work"); }
CUgraphExec mg_capture_end(CUstream s) {
    CUgraph g = nullptr;
    if (cu(cuStreamEndCapture(s, &g), "Recording GPU work") || !g) return nullptr;
    CUgraphExec x = nullptr;
    CUresult r = cuGraphInstantiate(&x, g, 0);
    cuGraphDestroy(g);
    return cu(r, "Preparing GPU work") ? nullptr : x;
}
int mg_launch(CUgraphExec g, CUstream s) { return cu(cuGraphLaunch(g, s), "Starting GPU work"); }
void mg_graph_free(CUgraphExec g) { cuGraphExecDestroy(g); }
int mg_thread() { return cu(cuCtxSetCurrent(g_ctx), "Selecting the GPU"); }
uint64_t mg_memory_used() { size_t f = 0, t = 0; cuMemGetInfo(&f, &t); return t - f; }
}
