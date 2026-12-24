#define _POSIX_C_SOURCE 200809L
#include <dirent.h>
#include <stdio.h>
#include <string.h>
#include <sys/utsname.h>

int main(void) {
    struct utsname system;
    if (uname(&system) == 0) {
        printf("Kernel: %s %s\n", system.sysname, system.release);
        printf("Machine: %s\n", system.machine);
    } else {
        perror("uname");
    }

    DIR *devices = opendir("/dev/accel");
    if (devices == NULL) {
        puts("NPU devices: unavailable (no /dev/accel directory)");
        return 0;
    }

    unsigned int count = 0;
    struct dirent *entry;
    while ((entry = readdir(devices)) != NULL) {
        if (strcmp(entry->d_name, ".") == 0 || strcmp(entry->d_name, "..") == 0) {
            continue;
        }
        printf("Accelerator: /dev/accel/%s\n", entry->d_name);
        ++count;
    }
    closedir(devices);
    printf("NPU device count: %u\n", count);
    return 0;
}
