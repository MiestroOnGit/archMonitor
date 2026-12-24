//! Header names that belong to the system, whatever files the project has.

/// The C standard library, up to C23.
const C: &str = "assert.h complex.h ctype.h errno.h fenv.h float.h inttypes.h iso646.h limits.h \
    locale.h math.h setjmp.h signal.h stdalign.h stdarg.h stdatomic.h stdbit.h stdbool.h \
    stdckdint.h stddef.h stdint.h stdio.h stdlib.h stdnoreturn.h string.h tgmath.h threads.h \
    time.h uchar.h wchar.h wctype.h";

/// The C++ standard library, up to C++26.
const CPP: &str = "algorithm any array atomic barrier bit bitset cassert ccomplex cctype cerrno \
    cfenv cfloat charconv chrono cinttypes ciso646 climits clocale cmath codecvt compare complex \
    concepts condition_variable contracts coroutine csetjmp csignal cstdalign cstdarg cstdbool \
    cstddef cstdint cstdio cstdlib cstring ctgmath ctime cuchar cwchar cwctype debugging deque \
    exception execution expected filesystem flat_map flat_set format forward_list fstream \
    functional future generator hazard_pointer hive initializer_list inplace_vector iomanip ios \
    iosfwd iostream istream iterator latch limits linalg list locale map mdspan memory \
    memory_resource mutex new numbers numeric optional ostream print queue random ranges ratio \
    rcu regex scoped_allocator semaphore set shared_mutex simd source_location span spanstream \
    sstream stack stacktrace stdexcept stdfloat stop_token streambuf string string_view strstream \
    syncstream system_error text_encoding thread tuple type_traits typeindex typeinfo \
    unordered_map unordered_set utility valarray variant vector version";

/// What POSIX adds to the C headers, in issue 7 or 8.
const POSIX: &str = "aio.h arpa/inet.h cpio.h devctl.h dirent.h dlfcn.h endian.h fcntl.h fmtmsg.h \
    fnmatch.h ftw.h glob.h grp.h iconv.h langinfo.h libgen.h libintl.h monetary.h mqueue.h ndbm.h \
    net/if.h netdb.h netinet/in.h netinet/tcp.h nl_types.h poll.h pthread.h pwd.h regex.h sched.h \
    search.h semaphore.h spawn.h strings.h stropts.h sys/ipc.h sys/mman.h sys/msg.h \
    sys/resource.h sys/select.h sys/sem.h sys/shm.h sys/socket.h sys/stat.h sys/statvfs.h \
    sys/time.h sys/times.h sys/types.h sys/uio.h sys/un.h sys/utsname.h sys/wait.h syslog.h tar.h \
    termios.h trace.h ulimit.h unistd.h utime.h utmpx.h wordexp.h";

/// Whether `<name>` is a header of the C or C++ standard library, or of POSIX.
pub(crate) fn is_system_header(name: &str) -> bool {
    let name = name.replace('\\', "/");
    [C, CPP, POSIX]
        .iter()
        .flat_map(|headers| headers.split_ascii_whitespace())
        .any(|header| header == name)
}

#[cfg(test)]
mod tests {
    use super::is_system_header;

    #[test]
    fn knows_c_cpp_and_posix_headers() {
        for name in ["string.h", "wctype.h", "vector", "cstring", "sys/stat.h"] {
            assert!(is_system_header(name), "{name}");
        }
        assert!(is_system_header("sys\\types.h"));
    }

    #[test]
    fn leaves_other_names_to_the_project() {
        for name in ["mylib/string.h", "config.h", "string.hpp", ""] {
            assert!(!is_system_header(name), "{name}");
        }
    }
}
