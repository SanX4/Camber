# Camber Camera: the Media Foundation virtual camera that shows Camber.exe's video to other apps,
# and its tests. Build it with native/build.ps1.
cmake_minimum_required(VERSION 3.24)
project(CamberNative LANGUAGES CXX)
set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
option(CAMBER_IMAGE_TESTS_ONLY "Build portable image tests without Windows SDK" OFF)
enable_testing()
add_executable(Camber.ImageTests tests/image_tests.cpp virtual-camera/frame_transform.cpp)
add_test(NAME image-transforms COMMAND Camber.ImageTests)
if(CAMBER_IMAGE_TESTS_ONLY)
  return()
endif()
if(NOT MSVC)
  message(FATAL_ERROR "Camber Camera needs MSVC and the Windows 11 SDK. Portable tests: -DCAMBER_IMAGE_TESTS_ONLY=ON")
endif()
add_compile_definitions(UNICODE _UNICODE NOMINMAX WIN32_LEAN_AND_MEAN)

add_library(Camber.Camera SHARED virtual-camera/dllmain.cpp virtual-camera/media_source.cpp virtual-camera/frame_reader.cpp virtual-camera/frame_transform.cpp virtual-camera/Camber.Camera.def)
target_link_libraries(Camber.Camera PRIVATE mfplat mfuuid advapi32 runtimeobject bcrypt)
# The C++ runtime is linked in, so Setup installs no Visual C++ Redistributable.
set_property(TARGET Camber.Camera PROPERTY MSVC_RUNTIME_LIBRARY "MultiThreaded")

add_executable(Camber.ActivationTests tests/activation_tests.cpp)
target_link_libraries(Camber.ActivationTests PRIVATE mfplat mfuuid ole32 advapi32 bcrypt)
add_dependencies(Camber.ActivationTests Camber.Camera)
add_test(NAME camera-source-activation COMMAND Camber.ActivationTests)

add_executable(Camber.FrameProofTests tests/frame_proof_tests.cpp virtual-camera/frame_reader.cpp virtual-camera/frame_transform.cpp)
target_link_libraries(Camber.FrameProofTests PRIVATE mfplat mfuuid ole32 advapi32 bcrypt)
add_test(NAME frame-ownership-proof COMMAND Camber.FrameProofTests)

add_executable(Camber.SecurityTests tests/security_tests.cpp)
target_link_libraries(Camber.SecurityTests PRIVATE advapi32)
add_test(NAME frame-object-acl COMMAND Camber.SecurityTests)

# A manual check for a PC with Camber installed. It opens only the Camber virtual camera and is not
# part of the default test run.
add_executable(Camber.InstalledCameraTest tests/installed_camera_test.cpp)
target_link_libraries(Camber.InstalledCameraTest PRIVATE mf mfplat mfuuid mfreadwrite mfsensorgroup ole32 advapi32)

# The version comes from Cargo.toml at the repository root, like every other part of Camber.
file(READ "${CMAKE_CURRENT_SOURCE_DIR}/../Cargo.toml" CAMBER_MANIFEST)
string(REGEX MATCH "\\[workspace\\.package\\][^[]*\nversion = \"([^\"]+)\"" CAMBER_VERSION_MATCH "${CAMBER_MANIFEST}")
set(CAMBER_BUILD_VERSION "${CMAKE_MATCH_1}")
if(NOT CAMBER_BUILD_VERSION)
  message(FATAL_ERROR "No workspace version in Cargo.toml")
endif()
string(REGEX MATCH "^([0-9]+)\\.([0-9]+)\\.([0-9]+)" CAMBER_VERSION_CORE "${CAMBER_BUILD_VERSION}")
set(CAMBER_VERSION_NUMERIC "${CMAKE_MATCH_1},${CMAKE_MATCH_2},${CMAKE_MATCH_3},0")
set(CAMBER_BINARY_NAME Camber.Camera)
set(CAMBER_FILE_TYPE "VFT_DLL")
configure_file(common/version.rc.in "${CMAKE_CURRENT_BINARY_DIR}/Camber.Camera.version.rc" @ONLY)
target_sources(Camber.Camera PRIVATE "${CMAKE_CURRENT_BINARY_DIR}/Camber.Camera.version.rc")
