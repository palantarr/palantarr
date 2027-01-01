# Built in the plugin's image (../Dockerfile), against its own libraries.
# SHARED is crates/session-program/c.
SHARED ?= ../../../crates/session-program/c
PACKAGES = libvlc vlc-plugin libbluray dvdread x264 opus libturbojpeg libseccomp
CFLAGS += -std=gnu17 -O2 -Wall -Wextra -Werror -Wno-unused-result -fstack-protector-strong -D_FORTIFY_SOURCE=2 -D_GNU_SOURCE \
	-I$(SHARED) $(shell pkg-config --cflags $(PACKAGES))
LDFLAGS += -Wl,-z,relro,-z,now
LDLIBS += $(shell pkg-config --libs $(PACKAGES)) -lvlccore -lpthread -lm
VPATH = $(SHARED)

MODULES = $(patsubst %,modules/libdisc_%_plugin.so,blend fed pace)

all: disc-player $(MODULES)

disc-player: player.o wire.o commands.o confine.o disc.o video.o track.o still.o audio.o watch.o picture.o sound.o stream.o
	$(CC) $(LDFLAGS) -Wl,--export-dynamic-symbol=bd_get_disc_info -o $@ $^ $(LDLIBS)

# VLC finds them by VLC_PLUGIN_PATH.
modules/libdisc_%_plugin.so: %.c
	mkdir -p modules
	$(CC) $(CFLAGS) -O3 -fPIC -shared -DMODULE_STRING='"disc_$*"' $(LDFLAGS) -o $@ $< $(shell pkg-config --libs vlc-plugin)

# What the player may do once confined, and the discs it refuses.
check: test
	./test

test: test.o test_still.o wire.o commands.o confine.o disc.o track.o still.o
	$(CC) $(LDFLAGS) -o $@ $^ $(LDLIBS)

clean:
	rm -rf disc-player test modules *.o

.PHONY: all check clean
