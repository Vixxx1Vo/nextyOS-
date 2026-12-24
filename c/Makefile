CC ?= cc
CFLAGS ?= -O2 -Wall -Wextra -Werror -std=c11
LDFLAGS ?= -static
.PHONY: all clean
all: nexty-hwprobe
nexty-hwprobe: nexty-hwprobe.c
	$(CC) $(CFLAGS) $(LDFLAGS) -o $@ $<
clean:
	rm -f nexty-hwprobe
