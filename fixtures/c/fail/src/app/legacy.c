#include <stdio.h>
#include "missing/header.h"

struct Outer {
    struct Inner {
        int x;
    } inner;
};

int main(void) {
    printf("%d\n", 1);
    return 0;
}
