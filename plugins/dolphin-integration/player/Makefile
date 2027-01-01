# Built in the plugin's image (../Dockerfile), against its own libraries.
# SHARED is crates/session-program/c.
SHARED ?= ../../../crates/session-program/c
PACKAGES = x11 xext x264 opus libturbojpeg libseccomp
CFLAGS += -std=gnu17 -O3 -Wall -Wextra -Werror -Wno-unused-result -fstack-protector-strong -D_FORTIFY_SOURCE=2 -D_GNU_SOURCE \
	-I$(SHARED) $(shell pkg-config --cflags $(PACKAGES))
LDFLAGS += -Wl,-z,relro,-z,now
LDLIBS += $(shell pkg-config --libs $(PACKAGES)) -lpthread
VPATH = $(SHARED)

all: dolphin-player

dolphin-player: player.o screen.o heard.o confine.o wire.o picture.o sound.o stream.o
	$(CC) $(LDFLAGS) -o $@ $^ $(LDLIBS)

# What a game may do once confined.
check: test
	./test

test: test.o confine.o
	$(CC) $(LDFLAGS) -o $@ $^ $(LDLIBS)

clean:
	rm -rf dolphin-player test *.o

.PHONY: all check clean
