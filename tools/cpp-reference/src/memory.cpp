// SPDX-License-Identifier: MPL-2.0
// The memory the program asks for comes filled with one byte: 0, or that of RSZ_REF_FILL. What the C++ reads without having set
// it is then the same in every run, and a run with another byte shows whether a result hangs on it.
#include <cstdlib>
#include <cstring>
#include <new>

namespace
{
int filling()
{
	static int const byte{[] {
		auto const *const text{std::getenv("RSZ_REF_FILL")};
		return text != nullptr ? std::atoi(text) & 0xff : 0;
	}()};
	return byte;
}

void *filled(std::size_t const Size)
{
	auto *const memory{std::malloc(Size != 0 ? Size : 1)};
	if (memory == nullptr)
	{
		throw std::bad_alloc{};
	}
	return std::memset(memory, filling(), Size);
}
} // namespace

void *operator new(std::size_t const Size)
{
	return filled(Size);
}
void *operator new[](std::size_t const Size)
{
	return filled(Size);
}
void operator delete(void *const Memory) noexcept
{
	std::free(Memory);
}
void operator delete[](void *const Memory) noexcept
{
	std::free(Memory);
}
void operator delete(void *const Memory, std::size_t) noexcept
{
	std::free(Memory);
}
void operator delete[](void *const Memory, std::size_t) noexcept
{
	std::free(Memory);
}
