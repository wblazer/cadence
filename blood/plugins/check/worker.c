#include "../render/ipc.c"
#include <assert.h>
#include <math.h>
#include <stdio.h>

int main(int argc, char **argv) {
    setbuf(stdout, NULL);
    assert(argc == 3 && getuid() != 0 && argv[1][0] == '/' && strlen(argv[2]) == 64);
    int abi = cadence_plugins_landlock();
    printf("uid=%d Landlock=%d\n", getuid(), abi);
    if (abi < 3) {
        assert(!cadence_plugins_start((const uint8_t *)"{}", 2));
        puts("PASS: failed closed without Landlock ABI 3");
        return 0;
    }
    for (int test = 0; test < 7; ++test) {
        const char *op = test < 2 ? "list" : test == 2 ? "probe" : "play";
        char request[8192], response[16385] = {0};
        int n = snprintf(request, sizeof request,
            "{\"op\":\"%s\",\"rate\":48000,\"devices\":[{\"binary\":{\"path\":\"%s\",\"sha256\":\"%s\"},"
            "\"clap_id\":\"dev.cadence.test.calibration\",\"slot\":{\"name\":\"Calibration\",\"kind\":\"effect\","
            "\"wet\":0.5,\"params\":[{\"id\":7,\"value\":0.5,\"motion\":1.5},{\"id\":8,\"value\":%d}]}}]}",
            op, argv[1], test ? argv[2] : "0000000000000000000000000000000000000000000000000000000000000000",
            test > 3 ? test-3 : 0);
        assert(n > 0 && n < (int)sizeof request);
        uint64_t h = cadence_plugins_start((uint8_t *)request, n);
        assert(h);
        n = cadence_plugins_reply(h, (uint8_t *)response, sizeof response-1);
        assert(test ? n > 0 && n < (int)sizeof response : n <= 0);
        printf("%s: %s\n", op, test ? response : "wrong SHA rejected");
        if (test == 1) assert(!strcmp(response,"[\"dev.cadence.test.calibration\"]"));
        if (test == 2) assert(strstr(response,"\"name\":\"Gain\"") && strstr(response,"\"id\":8"));
        for (int block = 0; test >= 3 && block < 3; ++block) {
            double timing[8] = {0,120,0,1,block == 0,0.5*block,0,block+1}, serial = 0;
            float audio[512] = {1,-1};
            int32_t events[1024] = {0};
            int64_t start = now();
            assert(cadence_audio_plugins_send(h,1,timing,8,audio,512,events,1024) == 1);
            int rc = cadence_audio_plugins_recv(h,1,&serial,1,audio,512);
            if (test > 3) {
                assert(rc == -1);
                printf("Fault %d rejected in %lld ms\n", test-3, (long long)(now()-start));
                break;
            }
            assert(rc == 1 && serial == block+1 && audio[0] == .75+.25*block && audio[1] == -audio[0]);
            printf("Motion %g: %.3f %.3f\n",timing[5],audio[0],audio[1]);
        }
        cadence_plugins_stop(h);
    }
    puts("PASS: isolated fixture probe, stereo controls, crash, hang and non-finite output");
}
