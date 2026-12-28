/* A process of the made-up computer of the screenshots. It reads the tree of processes in
 * $DEMO/tree and becomes line $DEMO_LINE of it, after starting its children, so each one has the
 * name, the command line, the parent, the load, the memory and the ports the tree gives it.
 *
 * A line: DEPTH|PROGRAM|CPU % of one thread|MB|PORTS|COMMAND LINE
 * A port: 8080 listens, >443 connects and >443:900 also receives about 900 KB each second.
 */
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/prctl.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>

#define LINES 128
static char text[LINES][256];
static int depth[LINES], count;
/* The sockets that listen, the ones that were accepted, and the ones with traffic. */
static int listening[8], listeners, accepted[32], guests, asking[8], kilobytes[8], askers;

static void spawn(int line) {
    char copy[256], *field[6], *words[24], path[256], env_line[32], env_demo[256];
    int n = 0, w = 0;
    strcpy(copy, text[line]);
    for (char *at = copy; n < 6; at = NULL)
        if (!(field[n++] = strtok(at, "|"))) break;
    for (char *at = field[5]; w < 23; at = NULL)
        if (!(words[w++] = strtok(at, " "))) break;
    words[23] = NULL;
    snprintf(path, sizeof path, "%s/bin/%s", getenv("DEMO"), field[1]);
    snprintf(env_line, sizeof env_line, "DEMO_LINE=%d", line);
    snprintf(env_demo, sizeof env_demo, "DEMO=%s", getenv("DEMO"));
    if (fork() == 0) {
        char *env[] = {env_line, env_demo, NULL};
        execve(path, words, env);
        _exit(1);
    }
}

static void open_port(const char *port) {
    int out = *port == '>';
    struct sockaddr_in to = {.sin_family = AF_INET, .sin_port = htons(atoi(port + out))};
    int s = socket(AF_INET, SOCK_STREAM, 0), yes = 1;
    /* Addresses for documentation, added to the loopback of the sandbox. */
    inet_pton(AF_INET, out ? "198.51.100.24" : "0.0.0.0", &to.sin_addr);
    setsockopt(s, SOL_SOCKET, SO_REUSEADDR, &yes, sizeof yes);
    if (!out) {
        bind(s, (struct sockaddr *)&to, sizeof to);
        listen(s, 64);
        fcntl(s, F_SETFL, O_NONBLOCK);
        if (listeners < 8) listening[listeners++] = s;
        return;
    }
    struct sockaddr_in from = {.sin_family = AF_INET};
    inet_pton(AF_INET, "192.0.2.10", &from.sin_addr);
    bind(s, (struct sockaddr *)&from, sizeof from);
    for (int i = 0; i < 50 && connect(s, (struct sockaddr *)&to, sizeof to); i++) usleep(100000);
    fcntl(s, F_SETFL, O_NONBLOCK);
    if (strchr(port, ':') && askers < 8) {
        kilobytes[askers] = atoi(strchr(port, ':') + 1);
        asking[askers++] = s;
    }
}

/* Who listens answers with 16 times what it gets. Called every tenth of a second. */
static void talk(double wave) {
    static char data[1 << 18];
    for (int i = 0; i < listeners; i++)
        for (int s; guests < 32 && (s = accept4(listening[i], NULL, NULL, SOCK_NONBLOCK)) >= 0;)
            accepted[guests++] = s;
    for (int i = 0; i < guests; i++) {
        long got = read(accepted[i], data, sizeof data / 16);
        if (got > 0) write(accepted[i], data, got * 16);
    }
    for (int i = 0; i < askers; i++) {
        while (read(asking[i], data, sizeof data) > 0);
        write(asking[i], data, (long)(kilobytes[i] * wave * 1024 / 160));
    }
}

int main(void) {
    char path[256], *line_text = getenv("DEMO_LINE");
    int line = line_text ? atoi(line_text) : 0;
    signal(SIGCHLD, SIG_IGN);
    prctl(PR_SET_PDEATHSIG, SIGKILL);
    snprintf(path, sizeof path, "%s/tree", getenv("DEMO"));
    FILE *file = fopen(path, "r");
    while (file && count < LINES && fgets(text[count], 256, file)) {
        text[count][strcspn(text[count], "\n")] = 0;
        depth[count] = atoi(text[count]);
        count++;
    }
    for (int i = line + 1; i < count && depth[i] > depth[line]; i++)
        if (depth[i] == depth[line] + 1) spawn(i);

    double cpu = 0;
    long mb = 0;
    char ports[128] = "";
    sscanf(text[line], "%*d|%*[^|]|%lf|%ld|%127[^|]", &cpu, &mb, ports);
    char *memory = malloc(mb << 20);
    for (long i = 0; i < mb << 20; i += 4096) memory[i] = 1;
    for (char *port = strtok(ports, " "); port; port = strtok(NULL, " "))
        if (*port != '-') open_port(port);

    srand(line * 7 + 1);
    for (int tick = 0;; tick++) {
        /* A tenth of a second, busy for its share, with some swing so the chart is alive. */
        double wave = 0.7 + 0.6 * rand() / RAND_MAX;
        if (tick % 97 < 12) wave *= 1.5;
        talk(wave);
        double busy = cpu / 100 * wave;
        if (busy > 0.98) busy = 0.98;
        struct timespec start, now;
        clock_gettime(CLOCK_MONOTONIC, &start);
        do clock_gettime(CLOCK_MONOTONIC, &now);
        while ((now.tv_sec - start.tv_sec) + (now.tv_nsec - start.tv_nsec) / 1e9 < busy / 10);
        usleep((1 - busy) * 100000);
    }
}
