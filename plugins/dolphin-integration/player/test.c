/* What a game's code could try, tried: `make check`. */
#include <fcntl.h>
#include <linux/netlink.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

#include "confine.h"

static int failures;

static void check(int as_it_should, const char *what)
{
    printf("%s %s\n", as_it_should ? "ok  " : "FAIL", what);
    failures += !as_it_should;
}

/* Whether it opened; it's closed again. */
static int opened(int file)
{
    if (file >= 0) close(file);
    return file >= 0;
}

static int opens(const char *path, int how)
{
    return opened(open(path, how, 0600));
}

static int talks(int family, int type, int protocol)
{
    return opened(socket(family, type, protocol));
}

static void *in_a_thread(void *unused)
{
    check(!talks(AF_INET, SOCK_STREAM, 0), "nor does a thread's");
    return unused;
}

static void files(void)
{
    check(opens("given/read/game", O_RDONLY), "what it's given is read");
    check(!opens("given/read/game", O_WRONLY), "and not written");
    check(!opens("given/read/new", O_CREAT | O_WRONLY), "nor added to");
    check(opens("given/write/save", O_CREAT | O_WRONLY), "its own folder is written");
    check(rename("given/write/save", "given/write/deeper/save") == 0, "and moved in, folder to folder");
    check(rename("given/write/deeper/save", "given/read/save") != 0, "not out of it");
    check(!opens("another", O_RDONLY), "another's file isn't read");
    check(!opens("/tmp/dolphin-test", O_CREAT | O_WRONLY), "nothing is written elsewhere");
    check(opens("/etc/ld.so.cache", O_RDONLY), "the system's libraries are read");
}

static void calls(void)
{
    pthread_t thread;
    check(talks(AF_UNIX, SOCK_STREAM, 0), "a socket of this machine's opens");
    check(talks(AF_NETLINK, SOCK_RAW, NETLINK_KOBJECT_UEVENT), "devices can be listened for");
    check(!talks(AF_NETLINK, SOCK_RAW, NETLINK_ROUTE), "the network's own settings can't be read");
    check(!talks(AF_INET, SOCK_STREAM, 0) && !talks(AF_INET6, SOCK_DGRAM, 0), "no network's does");
    check(!talks(AF_PACKET, SOCK_RAW, 0) && !talks(AF_BLUETOOTH, SOCK_RAW, 0), "nor any other's");
    check(pthread_create(&thread, NULL, in_a_thread, NULL) == 0 && pthread_join(thread, NULL) == 0, "threads start");
    check(fork() < 0, "a process doesn't");
    check(kill(getppid(), 0) != 0, "another isn't signalled");
    /* Which would end this with a failure. */
    execl("/usr/bin/false", "false", (char *)NULL);
    check(1, "another program isn't run");
}

int main(void)
{
    static const struct given GIVEN[] = { { "given/read", 0 }, { "given/write", 1 }, { NULL, 0 } };
    char folder[] = "/tmp/dolphin-player-XXXXXX";
    if (!mkdtemp(folder) || chdir(folder) != 0) return 1;
    if (mkdir("given", 0700) || mkdir("given/read", 0700) || mkdir("given/write", 0700)) return 1;
    if (mkdir("given/write/deeper", 0700)) return 1;
    if (!opens("given/read/game", O_CREAT | O_WRONLY) || !opens("another", O_CREAT | O_WRONLY)) return 1;
    const char *why = confine(GIVEN, "/usr/bin/true");
    check(!why, why ? why : "a game is confined");
    if (why) return 1;
    files();
    calls();
    printf("%d failed\n", failures);
    fflush(stdout);
    return failures != 0;
}
