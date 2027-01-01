#include "confine.h"

#include <errno.h>
#include <fcntl.h>
#include <linux/landlock.h>
#include <linux/netlink.h>
#include <seccomp.h>
#include <stdint.h>
#include <sys/prctl.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

#define READ (LANDLOCK_ACCESS_FS_READ_FILE | LANDLOCK_ACCESS_FS_READ_DIR)
#define WRITE (LANDLOCK_ACCESS_FS_WRITE_FILE | LANDLOCK_ACCESS_FS_REMOVE_DIR | LANDLOCK_ACCESS_FS_REMOVE_FILE \
    | LANDLOCK_ACCESS_FS_MAKE_DIR | LANDLOCK_ACCESS_FS_MAKE_REG | LANDLOCK_ACCESS_FS_REFER)
#define OF_A_FOLDER (LANDLOCK_ACCESS_FS_READ_DIR | LANDLOCK_ACCESS_FS_REMOVE_DIR | LANDLOCK_ACCESS_FS_REMOVE_FILE \
    | LANDLOCK_ACCESS_FS_MAKE_DIR | LANDLOCK_ACCESS_FS_MAKE_REG | LANDLOCK_ACCESS_FS_REFER)
/* To REFER, a file moved from folder to folder: Dolphin writes a console's
 * settings so. */
#define EVERY ((LANDLOCK_ACCESS_FS_REFER << 1) - 1)

/* Allows `access` at `path` and below it; one that isn't there is no loss.
 * A rule is for the file, not its name, and some shared folders (9p, as
 * Docker Desktop's are) give a new one each time it's looked up: held open,
 * in the program run too, it stays the one found. */
static int allow(int rules, const char *path, uint64_t access)
{
    int at = open(path, O_PATH);
    if (at < 0) return errno == ENOENT ? 0 : -1;
    struct stat is;
    if (fstat(at, &is) == 0 && !S_ISDIR(is.st_mode)) access &= ~(uint64_t)OF_A_FOLDER;
    struct landlock_path_beneath_attr rule = { .allowed_access = access, .parent_fd = at };
    return syscall(SYS_landlock_add_rule, rules, LANDLOCK_RULE_PATH_BENEATH, &rule, 0) ? -1 : 0;
}

static int confine_files(const struct given *given, const char *runs)
{
    static const char *const SYSTEM[] = { "/usr", "/lib", "/lib64", "/etc", "/proc", "/sys", "/dev/urandom",
                                          "/dev/random" };
    /* What an ELF program is started by. */
    static const char *const STARTS[] = { "/lib64/ld-linux-x86-64.so.2" };
    struct landlock_ruleset_attr handled = { .handled_access_fs = EVERY };
    int rules = (int)syscall(SYS_landlock_create_ruleset, &handled, sizeof handled.handled_access_fs, 0);
    if (rules < 0) return -1;
    int failed = allow(rules, runs, READ | LANDLOCK_ACCESS_FS_EXECUTE);
    for (; given->path; given++) failed = failed || allow(rules, given->path, given->writes ? READ | WRITE : READ);
    for (size_t i = 0; i < sizeof SYSTEM / sizeof *SYSTEM; i++) failed = failed || allow(rules, SYSTEM[i], READ);
    for (size_t i = 0; i < sizeof STARTS / sizeof *STARTS; i++)
        failed = failed || allow(rules, STARTS[i], READ | LANDLOCK_ACCESS_FS_EXECUTE);
    failed = failed || allow(rules, "/dev/shm", READ | WRITE) || allow(rules, "/dev/null", READ | WRITE);
    /* A graphics card, where the pod has one. */
    failed = failed || allow(rules, "/dev/dri", READ | WRITE);
    failed = failed || syscall(SYS_landlock_restrict_self, rules, 0);
    close(rules);
    return failed ? -1 : 0;
}

static int confine_calls(void)
{
    static const int NEVER[] = {
        SCMP_SYS(listen), SCMP_SYS(accept), SCMP_SYS(accept4), SCMP_SYS(fork), SCMP_SYS(vfork), SCMP_SYS(execveat),
        SCMP_SYS(ptrace), SCMP_SYS(process_vm_readv), SCMP_SYS(process_vm_writev), SCMP_SYS(pidfd_open),
        SCMP_SYS(pidfd_getfd), SCMP_SYS(pidfd_send_signal), SCMP_SYS(io_uring_setup), SCMP_SYS(io_uring_enter),
        SCMP_SYS(bpf), SCMP_SYS(perf_event_open), SCMP_SYS(userfaultfd), SCMP_SYS(unshare), SCMP_SYS(setns),
        SCMP_SYS(mount), SCMP_SYS(keyctl), SCMP_SYS(add_key), SCMP_SYS(request_key), SCMP_SYS(tkill),
        SCMP_SYS(rt_sigqueueinfo), SCMP_SYS(rt_tgsigqueueinfo), SCMP_SYS(shmget), SCMP_SYS(shmat), SCMP_SYS(msgget),
        SCMP_SYS(semget),
    };
    scmp_filter_ctx filter = seccomp_init(SCMP_ACT_ALLOW);
    if (!filter) return -1;
    int failed = 0;
    for (size_t i = 0; i < sizeof NEVER / sizeof *NEVER; i++)
        failed = failed || seccomp_rule_add(filter, SCMP_ACT_ERRNO(EPERM), NEVER[i], 0);
    /* The screen is on a socket of this machine's: no network. The kernel's
     * word of a device that's plugged in is let through: Dolphin ends where
     * it can't listen for one. */
    for (unsigned family = 0; family < AF_NETLINK; family++)
        if (family != AF_UNIX)
            failed = failed || seccomp_rule_add(filter, SCMP_ACT_ERRNO(EACCES), SCMP_SYS(socket), 1,
                                                SCMP_A0(SCMP_CMP_EQ, family));
    failed = failed || seccomp_rule_add(filter, SCMP_ACT_ERRNO(EACCES), SCMP_SYS(socket), 1,
                                        SCMP_A0(SCMP_CMP_GT, AF_NETLINK));
    failed = failed || seccomp_rule_add(filter, SCMP_ACT_ERRNO(EACCES), SCMP_SYS(socket), 2,
                                        SCMP_A0(SCMP_CMP_EQ, AF_NETLINK),
                                        SCMP_A2(SCMP_CMP_NE, NETLINK_KOBJECT_UEVENT));
    /* Its own threads only: a new process shares neither memory nor signals. */
    failed = failed || seccomp_rule_add(filter, SCMP_ACT_ERRNO(EPERM), SCMP_SYS(clone), 1,
                                        SCMP_A0(SCMP_CMP_MASKED_EQ, 0x00010000 /* CLONE_THREAD */, 0));
    /* clone3's flags can't be read by a filter: libc then uses clone. */
    failed = failed || seccomp_rule_add(filter, SCMP_ACT_ERRNO(ENOSYS), SCMP_SYS(clone3), 0);
    scmp_datum_t me = (scmp_datum_t)getpid();
    failed = failed || seccomp_rule_add(filter, SCMP_ACT_ERRNO(EPERM), SCMP_SYS(kill), 1, SCMP_A0(SCMP_CMP_NE, me));
    failed = failed || seccomp_rule_add(filter, SCMP_ACT_ERRNO(EPERM), SCMP_SYS(tgkill), 1, SCMP_A0(SCMP_CMP_NE, me));
    failed = failed || seccomp_rule_add(filter, SCMP_ACT_ERRNO(EPERM), SCMP_SYS(prlimit64), 1, SCMP_A0(SCMP_CMP_NE, 0));
    failed = failed || seccomp_load(filter);
    seccomp_release(filter);
    return failed ? -1 : 0;
}

const char *confine(const struct given *given, const char *runs)
{
    if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0) return "The game couldn't be confined";
    if (confine_files(given, runs) != 0)
        return "The game couldn't be kept to its files: the server's kernel needs Landlock (Linux 5.19 or later)";
    if (confine_calls() != 0) return "The game couldn't be kept off the network";
    return NULL;
}
