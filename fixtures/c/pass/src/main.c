#include "app/math.h"

int main(void) {
    struct Point p;
    p.x = add(1, 2);
    p.y = 0;
    return p.x;
}
