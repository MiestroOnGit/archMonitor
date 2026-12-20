#ifndef APP_STORE_HPP
#define APP_STORE_HPP

class Store {
public:
    virtual ~Store() = default;
    virtual void save(int order) = 0;
};

class Clock {
public:
    virtual ~Clock() = default;
    virtual int now() = 0;
};

#endif
