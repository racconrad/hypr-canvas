CXX ?= g++
CXXFLAGS := -std=c++26 -fPIC -shared -Wall -Wextra -O2
INCLUDES := $(shell pkg-config --cflags hyprland)

TARGET := hypr-canvas.so
SRCS := main.cpp render.cpp input.cpp

all: $(TARGET)

$(TARGET): $(SRCS)
	$(CXX) $(CXXFLAGS) $(INCLUDES) $(SRCS) -o $(TARGET)

clean:
	rm -f $(TARGET)

.PHONY: all clean
