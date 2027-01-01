/* What a disc's code could try, tried: `make check`. */
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

#include "commands.h"
#include "confine.h"
#include "disc.h"
#include "test.h"
#include "wire.h"

static int failures;

void check(int as_it_should, const char *what)
{
    printf("%s %s\n", as_it_should ? "ok  " : "FAIL", what);
    failures += !as_it_should;
}

static int opens(const char *path, int how)
{
    int file = open(path, how, 0600);
    if (file >= 0) close(file);
    return file >= 0;
}

static void put(const char *path)
{
    int file = open(path, O_CREAT | O_WRONLY, 0600);
    if (file < 0 || write(file, "x", 1) != 1) abort();
    close(file);
}

/* The least index a Blu-ray has: a first program, a menu and no titles. */
static void put_index(const char *path)
{
    uint8_t index[108] = "INDX0200";
    index[11] = 78;
    index[43] = 34;
    index[81] = 26;
    index[82] = index[94] = 0x40;
    int file = open(path, O_CREAT | O_WRONLY, 0600);
    if (file < 0 || write(file, index, sizeof index) != sizeof index) abort();
    close(file);
}

static void *in_a_thread(void *unused)
{
    check(socket(AF_INET, SOCK_STREAM, 0) < 0, "nor does a thread's");
    return unused;
}

/* Where a place is, among a disc's titles. */
static void places(void)
{
    static const struct title TITLES[] = { { 1, 90000 }, { 2, 600000 }, { 3, 600500 } };
    struct place same = { 3, 600500, 61000, 0 }, moved = { 7, 90000, 5000, 0 }, other = { 1, 45000, 5000, 0 };
    struct place through = { 0, 0, 0, 0.5 }, past = { 1, 90000, 90000, 0 };
    check(place_among(TITLES, 3, &same) == 2 && same.time == 61000, "a place is in its own title");
    check(place_among(TITLES, 3, &moved) == 0 && moved.title == 1, "or the one as long, numbered otherwise");
    check(place_among(TITLES, 3, &other) < 0 && place_among(TITLES, 3, &past) < 0, "one of another disc is nowhere");
    check(place_among(TITLES, 3, &through) == 2 && through.time == 300250, "half way is half of the longest");
}

enum { FED = (3 << 20) + 5 };

static uint8_t fed_byte(size_t at)
{
    return (uint8_t)(at * 7 ^ at >> 20);
}

/* The player's end: reads a disc it's fed, confined. */
static void eats(void)
{
    static uint8_t got[2 << 20];
    char line[COMMAND_MAX];
    int right = 1;
    if (wire_open() != 0 || confine(NULL, "own") != NULL || commands_open() != 0) _exit(1);
    feed_open(FED);
    size_t from = (1 << 20) - 3;
    right = right && feed_read(from, got, sizeof got) == sizeof got;
    for (size_t i = 0; i < sizeof got; i++) right = right && got[i] == fed_byte(from + i);
    right = right && feed_read(FED - 2, got, 9) == 2 && got[1] == fed_byte(FED - 1);
    right = right && feed_read(FED, got, 9) == 0;
    right = right && command_next(line) && strcmp(line, "up") == 0;
    /* The first part is still kept: asked for once. */
    right = right && feed_read(5, got, 1) == 1 && got[0] == fed_byte(5);
    say("ended");
    right = right && !command_next(line) && feed_read(FED, got, 1) == 0;
    _exit(!right);
}

/* The plugin's end: answers what's asked. */
static int feeds(FILE *to, FILE *from)
{
    static uint8_t part[1 << 20];
    uint8_t header[16];
    int asked = 0;
    while (fread(header, sizeof header, 1, from) == 1) {
        char words[512] = "";
        size_t size = (size_t)header[14] << 8 | header[15];
        unsigned long long at, count;
        if (size >= sizeof words || fread(words, size, 1, from) != 1) return -1;
        if (sscanf(words, "read %llu %llu", &at, &count) != 2 || count > sizeof part) return asked;
        for (size_t i = 0; i < count; i++) part[i] = fed_byte(at + i);
        fprintf(to, "%sdata %llu\n", asked++ ? "" : "up\n", count);
        fwrite(part, count, 1, to);
        fflush(to);
    }
    return -1;
}

static void fed(void)
{
    int to[2], from[2], status = 1;
    if (pipe2(to, O_CLOEXEC) != 0 || pipe2(from, O_CLOEXEC) != 0) abort();
    pid_t child = fork();
    if (child == 0) {
        dup2(to[0], STDIN_FILENO);
        dup2(from[1], STDOUT_FILENO);
        close(to[1]);
        eats();
    }
    close(to[0]);
    close(from[1]);
    FILE *answers = fdopen(to[1], "w");
    check(feeds(answers, fdopen(from[0], "r")) == 4, "each part of a disc it's fed is asked for once");
    fclose(answers);
    waitpid(child, &status, 0);
    check(status == 0, "and is the disc's, with no file or socket opened");
}

/* In a process of its own, as it can't be undone. */
static void confined(void)
{
    const char *why = confine("disc", "own");
    check(why == NULL, why ? why : "confined");
    check(opens("disc/film", O_RDONLY), "its disc is read");
    check(!opens("disc/film", O_WRONLY) && !opens("disc/new", O_CREAT | O_WRONLY) && unlink("disc/film") != 0,
          "and never written");
    check(opens("own/new", O_CREAT | O_WRONLY), "its own folder is written");
    check(!opens("secret", O_RDONLY) && !opens("/tmp/new", O_CREAT | O_WRONLY), "no other file is opened");
    check(opens("/usr/share/doc", O_RDONLY | O_DIRECTORY), "the system's libraries are read");
    check(symlink("/", "own/link") != 0 && rename("disc/film", "own/film") != 0, "nothing is linked or moved in");
    int families[] = { AF_INET, AF_INET6, AF_UNIX, AF_NETLINK, AF_PACKET };
    int sockets = 0;
    for (size_t i = 0; i < sizeof families / sizeof *families; i++) sockets += socket(families[i], SOCK_DGRAM, 0) >= 0;
    check(sockets == 0, "no socket opens, of any family");
    pthread_t thread;
    check(pthread_create(&thread, NULL, in_a_thread, NULL) == 0 && pthread_join(thread, NULL) == 0, "threads run");
    check(fork() < 0, "no process starts");
    char *args[] = { "/usr/bin/true", NULL };
    check(execv(args[0], args) != 0 && errno == EPERM, "no program runs");
    check(kill(getppid(), 0) != 0 && kill(-1, 0) != 0 && kill(getpid(), 0) == 0, "no other process is signalled");
    struct rlimit limit;
    check(prlimit(getppid(), RLIMIT_NOFILE, NULL, &limit) != 0, "nor its limits touched");
    char environment[64];
    snprintf(environment, sizeof environment, "/proc/%d/environ", (int)getppid());
    int file = open(environment, O_RDONLY);
    check(file < 0 || read(file, environment, 1) <= 0, "nor its environment, with the plugin's keys, read");
    fflush(stdout);
    _exit(failures);
}

int main(void)
{
    char folder[] = "/tmp/disc-test-XXXXXX";
    if (!mkdtemp(folder) || chdir(folder) != 0 || mkdir("disc", 0700) || mkdir("own", 0700)) return 1;
    put("disc/film");
    put("secret");
    fflush(stdout);
    pid_t child = fork();
    if (child == 0) confined();
    int status = 1;
    waitpid(child, &status, 0);
    failures += status != 0;

    places();
    fflush(stdout);
    fed();
    struct disc disc;
    check(disc_read("own", &disc) != NULL, "a folder that's no disc is refused");
    mkdir("bluray", 0700);
    mkdir("bluray/BDMV", 0700);
    mkdir("bluray/AACS", 0700);
    put_index("bluray/BDMV/index.bdmv");
    put("bluray/AACS/Unit_Key_RO.inf");
    const char *why = disc_read("bluray", &disc);
    check(!why, why ? why : "what an encryption left beside a Blu-ray's video refuses nothing");
    stills("bluray");
    printf("%d failed\n", failures);
    return failures != 0;
}
