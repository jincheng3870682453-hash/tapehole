def run():
    n = int(input("n = "))
    total = 0
    for i in range(n):
        total = total + i
    print("sum =", total)
    return total


if __name__ == "__main__":
    run()
