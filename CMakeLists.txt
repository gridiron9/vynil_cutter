cmake_minimum_required(VERSION 3.20)
project(plotview VERSION 0.1.0 LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_AUTOMOC ON)

find_package(Qt6 REQUIRED COMPONENTS Widgets Gui Core)

# Build the Rust static library (`libplotview_core.a` / `plotview_core.lib`) via Cargo.
set(RUST_CORE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/core")
set(RUST_TARGET_DIR "${CMAKE_CURRENT_BINARY_DIR}/rust_target")

if(WIN32)
    set(RUST_STATIC_LIB "${RUST_TARGET_DIR}/release/plotview_core.lib")
else()
    set(RUST_STATIC_LIB "${RUST_TARGET_DIR}/release/libplotview_core.a")
endif()

add_custom_command(
    OUTPUT "${RUST_STATIC_LIB}"
    COMMAND cargo build --release --manifest-path "${RUST_CORE_DIR}/Cargo.toml" --target-dir "${RUST_TARGET_DIR}"
    WORKING_DIRECTORY "${RUST_CORE_DIR}"
    DEPENDS
        "${RUST_CORE_DIR}/Cargo.toml"
        "${RUST_CORE_DIR}/src/lib.rs"
        "${RUST_CORE_DIR}/src/parser.rs"
        "${RUST_CORE_DIR}/src/sender.rs"
        "${RUST_CORE_DIR}/src/ffi.rs"
    COMMENT "Building Rust static library plotview_core..."
)

add_custom_target(plotview_rust_build ALL DEPENDS "${RUST_STATIC_LIB}")

add_executable(plotview
    app/main.cpp
    app/MainWindow.h
    app/MainWindow.cpp
    app/PlotCanvas.h
    app/PlotCanvas.cpp
)

add_dependencies(plotview plotview_rust_build)

target_include_directories(plotview PRIVATE
    "${RUST_CORE_DIR}/include"
    "${CMAKE_CURRENT_SOURCE_DIR}/app"
)

target_link_libraries(plotview PRIVATE
    Qt6::Widgets
    Qt6::Gui
    Qt6::Core
    "${RUST_STATIC_LIB}"
)

# Link platform system libraries required by Rust's standard library (`std`).
# Note: `synchronization` (`synchronization.lib`) provides `WaitOnAddress` /
# `WakeByAddressSingle` futex primitives required by Rust's `std` on Windows.
if(WIN32)
    target_link_libraries(plotview PRIVATE ws2_32 userenv bcrypt ntdll synchronization)

    # Automatically deploy Qt 6 runtime DLLs next to plotview.exe after building on Windows.
    get_target_property(_qt_qmake Qt6::qmake IMPORTED_LOCATION)
    if(_qt_qmake)
        get_filename_component(_qt_bin_dir "${_qt_qmake}" DIRECTORY)
        if(EXISTS "${_qt_bin_dir}/windeployqt.exe")
            add_custom_command(TARGET plotview POST_BUILD
                COMMAND "${_qt_bin_dir}/windeployqt.exe" --no-translations "$<TARGET_FILE:plotview>"
                COMMENT "Deploying Qt6 runtime DLLs..."
            )
        endif()
    endif()
elseif(APPLE)
    target_link_libraries(plotview PRIVATE "-framework Security" "-framework Foundation")
else()
    target_link_libraries(plotview PRIVATE pthread dl m)
endif()
